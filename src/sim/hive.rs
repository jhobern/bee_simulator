use rand::{Rng, RngExt};
use serde::{Deserialize, Serialize};

use crate::geometry::Vec2;

use super::interior::*;
use super::time::{Clock, RainKind, Season, TICKS_PER_DAY};
use super::world::{Terrain, World};

/// What a foraging bee is collecting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resource {
    Nectar,
    Pollen,
    Water,
}

/// Why a travelling bee is on the move.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Purpose {
    ToFlower { tile: (i32, i32), kind: Resource },
    ToWater { tile: (i32, i32) },
    ToHive,
    Scout,
}

/// A bee is only ever in one of these states in the overworld: moving in a
/// straight line, sitting on a resource collecting, unloading at the hive, or
/// resting inside before its next trip.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum BeeState {
    Traveling {
        from: Vec2,
        to: Vec2,
        depart: u64,
        arrive: u64,
        purpose: Purpose,
    },
    Gathering {
        tile: (i32, i32),
        kind: Resource,
        ticks_since: u32,
    },
    /// Just landed with a load; handing it off / packing it into a cell.
    Unloading { until: u64 },
    /// A water carrier loitering at the hive, holding its water until the
    /// colony needs it for cooling. Ties the bee up (the cost of water duty).
    HoldingWater,
    /// Resting inside the hive (house/builder duty, or waiting out bad weather).
    InHive { until: u64 },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Bee {
    pub pos: Vec2,
    pub state: BeeState,
    pub carry: f32,
    pub carry_kind: Resource,
    pub born: u64,
    pub dies: u64,
}

/// What a bee animated *inside* the hive view is doing. Drives its colour and
/// what it does when it finishes its current walk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HallJob {
    /// A returning forager carrying a load up from the entrance to a cell.
    Deliver(Resource),
    /// Emptied (or outbound): walking back down and out of the hive entrance.
    Leaving,
    /// A house bee milling about the comb — only shown while the colony is home
    /// (most of them at night or in the rain).
    Resident,
    /// A worker that has walked to a cell to build or fill it and is loitering
    /// there until the job completes at the given tick.
    Working { until: u64 },
    /// A returned forager performing a waggle dance on the comb near the
    /// entrance to recruit nestmates, looping a figure-eight until `until`.
    Dancing { until: u64 },
}

/// A bee animated inside the hive view. Each is bound to a single frame face and
/// walks one straight leg between two cells; its on-screen position is derived
/// lazily from the leg's endpoints and the elapsed ticks, so animating them is
/// cheap no matter how many boxes are stacked. A `y` at or beyond the frame's
/// row count means the bee is down in the entrance approach below the comb.
#[derive(Clone, Copy, Debug)]
pub struct HallBee {
    pub frame: usize,
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub depart: u64,
    pub arrive: u64,
    pub job: HallJob,
}

impl HallBee {
    /// Interpolated frame-space position at `tick`.
    pub fn pos(&self, tick: u64) -> (f32, f32) {
        let span = self.arrive.saturating_sub(self.depart).max(1) as f32;
        let t = (tick.saturating_sub(self.depart) as f32 / span).clamp(0.0, 1.0);
        (
            self.from.0 + (self.to.0 - self.from.0) * t,
            self.from.1 + (self.to.1 - self.from.1) * t,
        )
    }

    fn arrived(&self, tick: u64) -> bool {
        tick >= self.arrive
    }
}

/// Interior walking speed, in cell-widths per tick, used to pace a bee's leg.
const INTERIOR_SPEED: f32 = 0.6;
/// Most resting house bees to animate at once (a packed brood box at night).
const MAX_RESIDENTS: usize = 520;
/// Ticks a worker loiters on a cell once it arrives, before the job "completes"
/// and the cell's new contents are revealed.
const WORK_LOITER: u64 = 36;
/// Cap on how many freshly changed cells get a walk-and-loiter worker per tick,
/// so an economy burst doesn't spawn a swarm; the rest reveal immediately.
const WORK_MAX_PER_TICK: usize = 6;

/// A pending change to a comb cell in the currently-viewed frame. The player
/// sees the cell keep its old look (`display`) until a worker bee has walked
/// over and loitered on it — `reveal_at` is the tick the new contents appear.
#[derive(Clone, Copy, Debug)]
pub struct WorkSpot {
    pub frame: usize,
    pub idx: usize,
    pub display: Cell,
    pub reveal_at: u64,
}

/// Ticks for a bee to walk a leg between two frame-space points. Cells are about
/// twice as tall as wide, so the vertical axis is scaled to match the display.
fn leg_ticks(from: (f32, f32), to: (f32, f32)) -> u64 {
    let dx = to.0 - from.0;
    let dy = (to.1 - from.1) * 2.0;
    let d = (dx * dx + dy * dy).sqrt();
    (d / INTERIOR_SPEED).max(5.0) as u64
}

/// Player-tunable behaviour for the colony.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct HiveSettings {
    /// Target share of foragers seeking pollen vs nectar (0..=1).
    pub pollen_ratio: f32,
    /// Shares of the worker force assigned to each outdoor job. These three are
    /// independent and always sum to <= 1; the remainder are indoor house bees
    /// (see `house_frac`), who both draw comb and receive incoming forage.
    pub gatherer_frac: f32,
    pub water_frac: f32,
    pub scout_frac: f32,
    /// Eggs the queen lays, as a share of her maximum rate (0..=1).
    pub egg_rate: f32,
    /// Target share of comb cells the colony tries to keep as empty drawn comb
    /// (0..=1). House bees draw fresh comb until this many cells are empty, then
    /// stop so they don't waste honey building comb that isn't needed.
    #[serde(default = "default_target_empty")]
    pub target_empty: f32,
    /// How far scouts are willing to fly from the hive (tiles).
    pub scout_range: f32,
}

fn default_target_empty() -> f32 {
    0.10
}

impl HiveSettings {
    /// Share of the worker force that stays inside as house bees: drawing comb
    /// when the colony needs it, receiving loads from foragers, packing cells
    /// and tending brood. This is whatever is left after the outdoor roles, so
    /// one indoor pool covers both building and unloading.
    pub fn house_frac(&self) -> f32 {
        (1.0 - self.gatherer_frac - self.water_frac - self.scout_frac).clamp(0.0, 1.0)
    }
}

impl Default for HiveSettings {
    fn default() -> Self {
        HiveSettings {
            pollen_ratio: 0.4,
            gatherer_frac: 0.6,
            water_frac: 0.05,
            scout_frac: 0.1,
            egg_rate: 0.5,
            target_empty: 0.10,
            scout_range: 24.0,
        }
    }
}

/// A full set of colony settings for each season. The player can tune the hive
/// differently through the year — for example rearing hard and drawing comb in
/// spring, then shutting brood and building down over winter to conserve honey.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SeasonalSettings {
    pub spring: HiveSettings,
    pub summer: HiveSettings,
    pub autumn: HiveSettings,
    pub winter: HiveSettings,
}

impl SeasonalSettings {
    pub fn get(&self, season: Season) -> &HiveSettings {
        match season {
            Season::Spring => &self.spring,
            Season::Summer => &self.summer,
            Season::Autumn => &self.autumn,
            Season::Winter => &self.winter,
        }
    }

    pub fn get_mut(&mut self, season: Season) -> &mut HiveSettings {
        match season {
            Season::Spring => &mut self.spring,
            Season::Summer => &mut self.summer,
            Season::Autumn => &mut self.autumn,
            Season::Winter => &mut self.winter,
        }
    }
}

impl Default for SeasonalSettings {
    fn default() -> Self {
        let base = HiveSettings::default();
        SeasonalSettings {
            // Spring: build up hard — plenty of brood and fresh comb.
            spring: HiveSettings {
                egg_rate: 0.9,
                target_empty: 0.20,
                ..base
            },
            // Summer: steady laying, keep a little comb ahead of the flow.
            summer: HiveSettings {
                egg_rate: 0.65,
                target_empty: 0.12,
                ..base
            },
            // Autumn: wind the brood nest down, stop drawing much comb.
            autumn: HiveSettings {
                egg_rate: 0.35,
                target_empty: 0.06,
                ..base
            },
            // Winter: no brood, no building — just conserve honey and stay warm.
            winter: HiveSettings {
                egg_rate: 0.0,
                water_frac: 0.0,
                scout_frac: 0.0,
                target_empty: 0.0,
                ..base
            },
        }
    }
}

/// Importance of a colony message. Higher levels win the on-screen banner when
/// several are raised together, and everything at `Notice` or above is kept in
/// the colony's rolling event log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MsgLevel {
    /// Fleeting UI feedback (a frame move, an excluder toggle). Banner only.
    Info,
    /// Something the colony did that's worth recording (comb full, box edits).
    Notice,
    /// A problem the player likely wants to react to (starvation, swarming).
    Alert,
}

/// One entry in the colony's rolling event log: what happened, how important it
/// was, and the in-game tick it happened at (so the log can show a timestamp).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogEntry {
    pub tick: u64,
    pub level: MsgLevel,
    pub text: String,
}

/// How many events the rolling log keeps before the oldest fall off the end.
const MSG_LOG_MAX: usize = 60;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hive {
    pub pos: (i32, i32),
    pub frames: Vec<Frame>,
    pub counts: CombCounts,
    pub selected_frame: usize,
    pub queen_frame: usize,
    pub queen_cell: (usize, usize),
    /// If set, a queen excluder sits directly above this box index (between box
    /// `n` and box `n+1`), confining the queen to boxes `0..=n`. `None` means no
    /// excluder, so she may roam the whole stack.
    #[serde(default)]
    pub queen_excluder: Option<usize>,
    /// The material of each stacked box, parallel to the box stack (index 0 is
    /// the brood box). Kept in step with `boxes()` by `sync_box_material`; the
    /// tier sets how much winter honey the box's airspace costs to keep warm.
    #[serde(default)]
    box_material: Vec<Material>,
    /// The hive floor's material. Together with the lid it forms the thermal
    /// envelope: a better-insulated floor and lid slow the nest's heat loss on
    /// cold days.
    #[serde(default)]
    pub floor: Material,
    /// The hive lid's material (see `floor`).
    #[serde(default)]
    pub lid: Material,
    pub bees: Vec<Bee>,
    pub settings: SeasonalSettings,
    pub known_flowers: Vec<(i32, i32)>,
    /// Waggle-dance recruitment: transient per-patch "advertising" that builds
    /// up when a forager returns with a full load and decays over time. It
    /// nudges other foragers toward recently-productive patches in
    /// `choose_flower`, so a rich find visibly draws a growing crowd — the
    /// colony's real recruitment behaviour. Rebuilt continuously from foraging,
    /// so it is never persisted.
    #[serde(skip)]
    flower_ads: std::collections::HashMap<(i32, i32), f32>,
    /// Interior-view animation only; rebuilt each tick while the hive view is
    /// open, so it is never persisted.
    #[serde(skip)]
    pub hall_bees: Vec<HallBee>,
    /// Pending cell changes in the viewed frame, held back until a worker bee
    /// has walked over and loitered on the cell. Interior-view only.
    #[serde(skip)]
    pub work_spots: Vec<WorkSpot>,
    /// Snapshot of the currently-viewed frame's cells, used to detect changes
    /// worth animating. Interior-view only.
    #[serde(skip)]
    snap: Vec<Cell>,
    /// Which frame `snap` was taken from (so a frame change re-snaps cleanly).
    #[serde(skip)]
    snap_frame: usize,
    /// The latest transient banner the panel is showing, if any, chosen by
    /// `note`. Drained by the app each tick into a wall-clock timer so it
    /// lingers a few seconds regardless of sim speed. Never persisted.
    #[serde(skip)]
    banner_pending: Option<(MsgLevel, String)>,
    /// A rolling log of noteworthy colony events (swarms, shortages, structural
    /// changes) stamped with the in-game tick, viewable from the hive.
    #[serde(default)]
    pub log: Vec<LogEntry>,
    /// Cached current tick, so message helpers can stamp log entries even when
    /// called from methods that don't take the clock (box edits, frame swaps).
    #[serde(skip)]
    now: u64,
    /// Number of water carriers currently loitering at the hive with water
    /// ready for cooling (recomputed each forage step).
    pub water: u32,
    /// Nearest water tile to the hive (cached; water crew fly here).
    pub water_source: Option<(i32, i32)>,
    /// Internal brood-nest temperature (°C). Has thermal inertia: it drifts
    /// toward the outside temperature, is warmed by the cluster's body heat, and
    /// cooled by fanning and evaporating water. Brood health tracks this.
    #[serde(default = "default_hive_temp")]
    pub hive_temp: f32,
    /// Temperature at the brood core (°C). A dense cluster concentrates its
    /// warmth here, so the core can stay near the ideal even when the box air
    /// (`hive_temp`) is much colder — brood chilling is judged from this.
    #[serde(default = "default_hive_temp")]
    pub brood_temp: f32,
    /// Fractional brood-loss carried between economy steps so heat/cold damage
    /// accrues smoothly rather than in whole-cell jumps.
    #[serde(default)]
    brood_loss_debt: f32,
    /// Tick of the last swarm, so a colony can't swarm again immediately.
    #[serde(default)]
    last_swarm: u64,
    /// While `Some(t)`, the colony has no laying queen and lays nothing until
    /// tick `t`, when a new queen quietly starts (a freshly split colony). The
    /// player can end it early by buying a queen. `None` = queenright.
    #[serde(default)]
    pub queenless_until: Option<u64>,
    /// How many swarms this colony has thrown (shown in the panel).
    #[serde(default)]
    pub swarms_issued: u32,
    lay_debt: f32,
    feed_debt: f32,
    build_debt: f32,
    build_food: f32,
    ripen_acc: f32,
    /// Fractional pollen owed to the open brood as nurse rations, carried
    /// between economy steps so a larva's protein draw accrues smoothly.
    #[serde(default)]
    nurse_pollen_debt: f32,
    /// Fractional honey/nectar owed to the open brood as nurse rations.
    #[serde(default)]
    nurse_food_debt: f32,
    /// Fractional starved-larva count carried between steps when the pollen
    /// stores can't cover the nurses' demand.
    #[serde(default)]
    brood_starve_debt: f32,
    /// Fractional pollen owed as adult upkeep, carried between economy steps.
    /// Adult bees (chiefly the younger house/nurse-age bees) eat pollen for
    /// their own protein, so a standing population is a modest but constant
    /// pollen sink even with no brood — which stops stored pollen piling up
    /// indefinitely and slowly draws the beebread hoard down over winter.
    #[serde(default)]
    adult_pollen_debt: f32,
}

fn default_hive_temp() -> f32 {
    BROOD_IDEAL
}

// Foraging tuning.
const FLIGHT_SPEED: f32 = 0.22;
// Ticks to gather one unit of a CARRY_CAPACITY load. Trimmed so a round trip
// (travel + gathering + unload) fits comfortably several times into a spring or
// summer day, giving foragers ~5 trips daily and making house-bee unloading
// capacity worth having.
const GATHER_TIME: u32 = 26;
const CARRY_CAPACITY: f32 = 5.0;
/// How long a forager spends visibly flying into or out of the resource
/// side-view near a tile, in ticks. Purely cosmetic: it sets the window over
/// which arriving bees descend to the flowers and departing bees climb away.
pub const SCENE_TRANSIT_TICKS: u64 = 240;
/// Characteristic spread (in tiles) of forage-target selection. Foragers pick a
/// known patch at random with weight `exp(-distance / FORAGE_SPREAD)`, so they
/// strongly favour nearby patches yet still fan out across many of them within
/// roughly this range instead of all beelining to the single closest one.
const FORAGE_SPREAD: f32 = 6.0;
/// How far a forager will hop when the blossom it was working runs dry: rather
/// than trailing home half-loaded it drifts to a nearby patch that still has
/// forage on offer, but only within this radius of where it is standing.
const HOP_RADIUS: f32 = 8.0;
/// Waggle-dance recruitment tuning. Advertising is added to a patch each time a
/// forager fills a full load there (`WAGGLE_BOOST`), capped (`WAGGLE_MAX`) so a
/// single bonanza can't monopolise the whole workforce, and decays a little
/// every forage step (`WAGGLE_DECAY`) as the news goes stale. `WAGGLE_GAIN`
/// sets how strongly a patch's standing advertising multiplies its odds of
/// being chosen in `choose_flower`, so productive patches visibly draw a crowd.
const WAGGLE_BOOST: f32 = 1.0;
const WAGGLE_MAX: f32 = 4.0;
const WAGGLE_DECAY: f32 = 0.985;
const WAGGLE_GAIN: f32 = 0.6;
/// Minimum standing patch advertising before returning foragers put on a
/// visible waggle dance in the interior view, and the most dancers shown at
/// once. Purely cosmetic — the recruitment maths lives in `choose_flower`.
const WAGGLE_DANCE_MIN: f32 = 0.8;
const WAGGLE_DANCERS_MAX: usize = 5;
/// Unload time when there are plenty of house bees to take the load.
const UNLOAD_FAST: u32 = 6;
/// Unload time when the returning bee has to stash its own load.
const UNLOAD_SLOW: u32 = 34;
/// How many water carriers may loiter at the hive holding water at once.
const WATER_RESERVE_CAP: usize = 24;

// Colony tuning.
const ECON_INTERVAL: u64 = 25;
const MAX_POP: usize = 2800;
const LIFESPAN_MIN: u64 = 22_000;
const LIFESPAN_MAX: u64 = 40_000;
/// Bees reared in autumn and winter become long-lived "winter bees" (the
/// diutinus caste): with no brood to feed and little foraging to wear them out,
/// they must carry the colony through to spring, so they live several times
/// longer than the summer foragers that burn out in a few weeks. Applied to the
/// lifespan of any bee that emerges in autumn or winter.
const WINTER_BEE_LIFESPAN_MULT: f32 = 3.5;
const FEED_PER_BEE_DAY: f32 = 0.05;
/// Temperature at/above which no extra food is burned for warmth.
const COMFORT_TEMP: f32 = 18.0;
/// Degrees below comfort that double the colony's food consumption.
const COLD_FEED_SCALE: f32 = 14.0;
/// Peak eggs the queen will lay in a day at full tilt. Sized so the brood ball
/// genuinely spreads across four or more frames: brood spends ~5 days in the
/// cell, so steady brood ≈ 5× the daily lay, and a strong spring lay of a few
/// hundred eggs a day fills a rounded ball spanning the central frames. A queen
/// this prolific builds the colony toward its several-thousand-bee cap instead
/// of stalling with too few bees to forage and build at once.
const MAX_EGGS_DAY: f32 = 300.0;
/// How far apart, in comb-cell widths, adjacent frames sit when measuring the
/// brood ball's spread across the frame stack (see `nest_dist`). Small enough
/// that a strong nest bulges across four or more frames, large enough that she
/// still fills the central frames' cores before the flanking ones.
const FRAME_GAP: f32 = 5.0;
const BUILD_PER_BUILDER_DAY: f32 = 9.0;
/// Nurse rations fed to each open larva per day. Pollen is the protein source
/// and honey the carbohydrate, so a spell of larvae puts a real, ongoing draw
/// on the pollen stores (the colony's usual pollen bottleneck) as well as the
/// honey. Eggs and capped brood aren't fed — only larvae eat.
const NURSE_POLLEN_PER_LARVA_DAY: f32 = 0.9;
const NURSE_HONEY_PER_LARVA_DAY: f32 = 0.6;
/// Pollen eaten by each adult bee per day as its own protein upkeep. Far
/// smaller than the nurses' per-larva ration, but it applies to the whole
/// standing population, brood or no brood, so it is the sink that keeps stored
/// pollen from piling up without bound. Non-fatal: if the pollen runs out the
/// adults simply go without (they can coast on honey), so this never starves
/// the colony the way a broodless pollen famine never kills bees in reality.
const ADULT_POLLEN_PER_BEE_DAY: f32 = 0.03;
/// Demand-driven forage steering. The player's "forage aim" slider sets the
/// resting pollen/nectar bias, but the colony pulls the *effective* split
/// toward whichever store is emptier relative to its target buffer — matching
/// how a real colony recruits more pollen foragers when pollen runs low against
/// a hungry brood, more nectar foragers in a food drawdown, and throttles
/// pollen collection right back once the beebread combs are full. Each store's
/// fill is judged against a target buffer of days of supply; the split is
/// steered by the log-ratio of the two fills, so a balanced colony sits at the
/// slider and only a large imbalance saturates. `FORAGE_AUTO_STRENGTH` is how
/// hard that imbalance pulls the split away from the slider.
const POLLEN_TARGET_DAYS: f32 = 3.0;
const FOOD_TARGET_DAYS: f32 = 10.0;
const FORAGE_AUTO_STRENGTH: f32 = 0.5;
/// Honey/nectar burned to secrete the wax for one comb cell. Drawing fresh comb
/// is a real investment in stores — it costs several times what a cell can go on
/// to hold — but not the crippling ten-to-one drain that a literal honey:wax
/// mass ratio would impose (a comb cell is reused for years and holds far more
/// than its own wax in honey over its life), which starved the colony faster
/// than it could build up.
const FOOD_PER_COMB: f32 = 4.0;
const HALL_CAP: usize = 14;
/// The temperature the colony regulates the brood nest toward (°C).
const BROOD_IDEAL: f32 = 35.0;
/// Safe brood band. When the internal nest temperature strays outside this,
/// developing brood is damaged — chilled below `BROOD_MIN`, cooked above
/// `BROOD_MAX`.
const BROOD_MIN: f32 = 32.0;
const BROOD_MAX: f32 = 38.0;
/// Heat conduction between the nest and the outside, per unit of hive surface
/// area, per day. Scaled by surface area so a taller stack swaps heat with the
/// environment faster.
const HIVE_CONDUCT: f32 = 0.5;
/// Fixed surface area (lid + floor) in full-box-wall equivalents, added to the
/// per-box wall area when sizing heat exchange.
const HIVE_SURFACE_BASE: f32 = 1.0;
/// Extra ventilation multiplier on conduction when house bees fan at full
/// strength, drawing cooler outside air through the hive.
const HIVE_FAN_BOOST: f32 = 2.0;
/// Warming the whole cluster of home bees can add to the nest at full cluster
/// strength (°C/day of thermogenesis).
const HIVE_HEAT_FULL: f32 = 60.0;
/// Number of home bees at which the cluster counts as "full strength" for
/// heating — a modest cluster already holds the nest well; beyond this there is
/// no extra benefit. Deliberately modest so that small colonies (a fresh 50-bee
/// package or a just-split nucleus) can still keep their nest warm; a big
/// colony simply saturates this, which is fine — extra bees don't heat harder.
const CLUSTER_FULL: f32 = 140.0;
/// Heat shed per water carrier's load evaporated, per economy step (°C).
const HIVE_WATER_COOL: f32 = 0.5;
/// Brood lost per degree outside the safe band, per day.
const BROOD_LOSS_PER_DEG_DAY: f32 = 6.0;
/// Home bees per brood cell at which the cluster fully protects the brood core.
/// With at least this cover the bees can hold the brood near the ideal even in
/// a cold box; with less, the core is only partly protected and chills.
const BROOD_COVER_FULL: f32 = 0.5;
/// Box-air temperature at (or below) which the colony is clustering as tightly
/// as it will — residents and the queen pack fully onto the brood nest.
const CLUSTER_COLD: f32 = 20.0;
/// Extra fraction of the cold-weather heating cost added for each full-depth
/// box stacked above the first: more empty airspace to keep warm burns more
/// honey. A shallow box adds only half as much (see `BoxKind::heat`).
const BOX_HEAT_PENALTY: f32 = 0.35;
/// A super isn't drawn out until the box below it is at least this fraction of
/// comb, so builders finish the nest before running ahead into empty airspace.
const BOX_BUILD_THRESHOLD: f32 = 0.6;

/// Minimum ticks between swarms so a colony can't split repeatedly.
const SWARM_COOLDOWN: u64 = 5 * TICKS_PER_DAY;
/// How full a box's share of the colony must be to feel overcrowded. Crowding
/// is judged against the cavity the colony actually has (its boxes), not the
/// global cap directly — a honey-bound colony that can't grow to the cap must
/// still be able to feel congested and swarm. The comfortable occupancy of one
/// box is the colony cap spread across the maximum stack (`MAX_POP/MAX_BOXES`),
/// so this threshold scales automatically if the simulation size is changed.
/// Adding a box raises the bar, which is how giving the bees room heads off a
/// swarm.
const SWARM_CROWD_FRAC: f32 = 0.9;
/// The brood nest counts as honey-bound (no room for the queen to lay) when the
/// free laying room on her brood frames drops to this fraction of their cells.
const SWARM_LAY_ROOM_FRAC: f32 = 0.10;
/// Minimum honey+nectar stores before a colony will risk splitting off a swarm,
/// in store units. Scaled by `CELL_UNITS` so it still represents the same
/// physical amount of food now that a cell holds several units.
const SWARM_FOOD_FLOOR: u32 = 180 * CELL_UNITS as u32;
/// Fraction of the colony that leaves with the old queen when it swarms.
const SWARM_LEAVE_FRAC: f32 = 0.5;

/// How long a freshly split colony goes without a laying queen before one
/// quietly starts (half a season). Buying a queen clears it immediately.
pub const QUEENLESS_TICKS: u64 = 5 * TICKS_PER_DAY;

/// How far a frame sits from its box's centre line (0 = central frames, larger
/// = outer frames). Used to pack stores from the outside in and to draw fresh
/// comb from the centre of a box outward.
fn frame_outerness(fi: usize) -> f32 {
    ((fi % FRAMES_PER_BOX) as f32 - (FRAMES_PER_BOX as f32 - 1.0) / 2.0).abs()
}

/// Lifespan for a bee emerging in the given season. Spring and summer bees get
/// the base (short) span; autumn and winter bees are reared as long-lived
/// winter bees so the colony can overwinter (see `WINTER_BEE_LIFESPAN_MULT`).
fn birth_lifespan(season: Season, rng: &mut impl Rng) -> u64 {
    let base = rng.random_range(LIFESPAN_MIN..LIFESPAN_MAX);
    match season {
        Season::Autumn | Season::Winter => (base as f32 * WINTER_BEE_LIFESPAN_MULT) as u64,
        _ => base,
    }
}

impl Hive {
    /// An empty colony shell: one deep box of bare foundation, no bees, no
    /// stores or brood, queenright. Shared by [`Hive::new`] (which seeds a
    /// lived-in starter colony on top) and [`Hive::new_split`] (which leaves it
    /// bare and queenless for a freshly split nucleus).
    fn empty(pos: (i32, i32), now: u64) -> Self {
        Hive {
            pos,
            frames: (0..NUM_FRAMES).map(|_| Frame::new()).collect(),
            counts: CombCounts::default(),
            selected_frame: BROOD_FRAMES[0],
            queen_frame: BROOD_FRAMES[0],
            queen_cell: (FRAME_COLS / 2, FRAME_ROWS / 2),
            queen_excluder: None,
            box_material: vec![Material::Pine; NUM_FRAMES / FRAMES_PER_BOX],
            floor: Material::Pine,
            lid: Material::Pine,
            bees: Vec::new(),
            settings: SeasonalSettings::default(),
            known_flowers: Vec::new(),
            flower_ads: std::collections::HashMap::new(),
            hall_bees: Vec::new(),
            work_spots: Vec::new(),
            snap: Vec::new(),
            snap_frame: usize::MAX,
            banner_pending: None,
            log: Vec::new(),
            now,
            water: 0,
            water_source: None,
            hive_temp: BROOD_IDEAL,
            brood_temp: BROOD_IDEAL,
            brood_loss_debt: 0.0,
            last_swarm: 0,
            queenless_until: None,
            swarms_issued: 0,
            lay_debt: 0.0,
            feed_debt: 0.0,
            build_debt: 0.0,
            build_food: 0.0,
            ripen_acc: 0.0,
            nurse_pollen_debt: 0.0,
            nurse_food_debt: 0.0,
            brood_starve_debt: 0.0,
            adult_pollen_debt: 0.0,
        }
    }

    pub fn new(pos: (i32, i32), now: u64, rng: &mut impl Rng) -> Self {
        let center: Vec2 = pos.into();
        let mut hive = Hive::empty(pos, now);
        for i in 0..50 {
            let lifespan = rng.random_range(LIFESPAN_MIN..LIFESPAN_MAX);
            hive.bees.push(Bee {
                pos: center,
                state: BeeState::InHive {
                    until: now + (i as u64) * 8,
                },
                carry: 0.0,
                carry_kind: Resource::Nectar,
                born: now,
                dies: now + lifespan,
            });
        }
        hive.seed(rng);
        hive.recount();
        hive
    }

    /// A fresh nucleus colony for a split: an empty deep box with no bees and no
    /// queen yet — the caller moves half the parent's bees and the chosen frames
    /// in via [`Hive::split_into`]. Queenless until it rears (or the player
    /// buys) a laying queen.
    pub fn new_split(pos: (i32, i32), now: u64) -> Self {
        let mut hive = Hive::empty(pos, now);
        hive.queenless_until = Some(now + QUEENLESS_TICKS);
        hive.recount();
        hive
    }

    /// Is this colony currently queenless (freshly split, no laying queen yet)?
    pub fn is_queenless(&self) -> bool {
        self.queenless_until.is_some()
    }

    /// Ticks remaining until a new queen starts laying on her own, or `None`
    /// when the colony is already queenright.
    pub fn queenless_remaining(&self, tick: u64) -> Option<u64> {
        self.queenless_until.map(|until| until.saturating_sub(tick))
    }

    /// Install a laying queen at once (the player bought one), ending any
    /// queenless period immediately.
    pub fn requeen(&mut self) {
        if self.queenless_until.take().is_some() {
            self.note(MsgLevel::Notice, "A mated queen was introduced");
        }
    }

    /// Frame indices that may be moved to a nucleus in a split: deep frames
    /// (the nuc is a single deep box) that hold at least one drawn cell, carry
    /// no brood, and aren't the queen's own frame. Honey/pollen/comb only —
    /// brood transfer is intentionally excluded for now.
    pub fn splittable_frames(&self) -> Vec<usize> {
        (0..self.frames.len())
            .filter(|&fi| {
                fi != self.queen_frame
                    && self.frames[fi].rows == FRAME_ROWS
                    && self.frames[fi].cells.iter().any(|c| !c.is_bare())
                    && !self.frames[fi].cells.iter().any(|c| c.is_brood())
            })
            .collect()
    }

    /// Split this colony into a fresh queenless nucleus at `pos`: move half the
    /// adult bees and the chosen `take` frames (their drawn comb and stores are
    /// transferred, leaving bare foundation behind in the parent). The parent
    /// keeps the queen. `take` entries are validated against
    /// [`Hive::splittable_frames`]; up to a boxful (8) are honoured.
    pub fn split_into(&mut self, pos: (i32, i32), now: u64, take: &[usize]) -> Hive {
        let mut child = Hive::new_split(pos, now);
        let center: Vec2 = pos.into();

        // Half the workforce leaves with the split (round up so a tiny colony
        // still yields a bee or two).
        let keep = self.bees.len().div_ceil(2);
        let mut moved = self.bees.split_off(keep);
        for bee in &mut moved {
            bee.pos = center;
            bee.state = BeeState::InHive { until: now };
        }
        child.bees = moved;

        // Move the chosen frames' contents across, oldest-eligible first, into
        // the nuc's bare deep frames. Reset the vacated parent slots to bare.
        let eligible = self.splittable_frames();
        let mut dest = 0usize;
        for &fi in take {
            if dest >= child.frames.len() {
                break;
            }
            if !eligible.contains(&fi) {
                continue;
            }
            if child.frames[dest].rows != self.frames[fi].rows {
                continue;
            }
            let len = self.frames[fi].cells.len();
            child.frames[dest].cells =
                std::mem::replace(&mut self.frames[fi].cells, vec![Cell::Bare; len]);
            dest += 1;
        }

        child.recount();
        self.recount();
        self.reset_interior_anim();
        child
    }

    /// Raise a colony message: show it on the panel banner and, for anything at
    /// `Notice` or above, record it in the rolling event log. Consecutive
    /// duplicate log entries are collapsed so a persistent condition (e.g. a
    /// season of "comb full") logs once rather than flooding the history. The
    /// banner keeps the most important message raised since it was last drained.
    pub fn note(&mut self, level: MsgLevel, text: impl Into<String>) {
        let text = text.into();
        if level >= MsgLevel::Notice {
            let dup = self.log.last().is_some_and(|e| e.text == text);
            if !dup {
                self.log.push(LogEntry { tick: self.now, level, text: text.clone() });
                if self.log.len() > MSG_LOG_MAX {
                    let overflow = self.log.len() - MSG_LOG_MAX;
                    self.log.drain(0..overflow);
                }
            }
        }
        // Keep the most important message until the app drains it, so a stray
        // low-priority note can't bump a fresh alert off the banner mid-tick.
        let keep = self
            .banner_pending
            .as_ref()
            .is_some_and(|(l, _)| *l > level);
        if !keep {
            self.banner_pending = Some((level, text));
        }
    }

    /// Take the pending banner message (level + text), if any, clearing it. The
    /// app calls this each tick to feed its wall-clock banner timer.
    pub fn take_banner(&mut self) -> Option<(MsgLevel, String)> {
        self.banner_pending.take()
    }

    /// Give the starting colony a lived-in look: drawn comb, some stores and a
    /// spread of brood in the centre frames.
    fn seed(&mut self, rng: &mut impl Rng) {
        for fi in 0..NUM_FRAMES {
            let central = BROOD_FRAMES.contains(&fi) || POLLEN_FRAMES.contains(&fi);
            let draw_prob = if central { 0.95 } else { 0.6 };
            for y in 0..FRAME_ROWS {
                for x in 0..FRAME_COLS {
                    let edge = x == 0 || y == 0 || x == FRAME_COLS - 1 || y == FRAME_ROWS - 1;
                    if !edge && rng.random::<f32>() < draw_prob {
                        self.frames[fi].set(x, y, Cell::Comb);
                    }
                }
            }
        }

        // Honey / nectar on the flank frames (heavier at the top).
        for &fi in &HONEY_FRAMES {
            for y in 0..FRAME_ROWS {
                for x in 0..FRAME_COLS {
                    if self.frames[fi].get(x, y).is_comb() {
                        let r: f32 = rng.random();
                        if y < FRAME_ROWS / 2 && r < 0.7 {
                            self.frames[fi].set(x, y, Cell::Honey(CELL_UNITS));
                        } else if r < 0.35 {
                            self.frames[fi]
                                .set(x, y, Cell::Nectar(rng.random_range(2..=6) as f32));
                        }
                    }
                }
            }
        }

        // Pollen band.
        for &fi in &POLLEN_FRAMES {
            for y in 0..FRAME_ROWS {
                for x in 0..FRAME_COLS {
                    if self.frames[fi].get(x, y).is_comb() && rng.random::<f32>() < 0.5 {
                        self.frames[fi].set(x, y, Cell::Pollen(rng.random_range(3..=6) as f32));
                    }
                }
            }
        }

        // Brood in the centre, ringed by a little pollen and nectar.
        for &fi in &BROOD_FRAMES {
            for y in 0..FRAME_ROWS {
                for x in 0..FRAME_COLS {
                    if !self.frames[fi].get(x, y).is_comb() {
                        continue;
                    }
                    let dx = x as f32 - FRAME_COLS as f32 / 2.0;
                    let dy = (y as f32 - FRAME_ROWS as f32 / 2.0) * 2.0;
                    let d = (dx * dx + dy * dy).sqrt();
                    if d < 11.0 {
                        let age_kind: f32 = rng.random();
                        let cell = if age_kind < 0.34 {
                            Cell::Egg {
                                age: rng.random_range(0..EGG_TICKS),
                            }
                        } else if age_kind < 0.67 {
                            Cell::Larva {
                                age: rng.random_range(0..LARVA_TICKS),
                            }
                        } else {
                            Cell::Capped {
                                age: rng.random_range(0..CAPPED_TICKS),
                            }
                        };
                        self.frames[fi].set(x, y, cell);
                    } else if d < 14.0 && rng.random::<f32>() < 0.6 {
                        self.frames[fi].set(x, y, Cell::Pollen(rng.random_range(3..=6) as f32));
                    } else if rng.random::<f32>() < 0.3 {
                        self.frames[fi].set(x, y, Cell::Nectar(rng.random_range(2..=6) as f32));
                    }
                }
            }
        }
    }

    pub fn recount(&mut self) {
        let mut c = CombCounts::default();
        for frame in &self.frames {
            for cell in &frame.cells {
                match cell {
                    Cell::Bare => c.bare += 1,
                    Cell::Comb => c.comb += 1,
                    Cell::Honey(a) => {
                        c.honey += a.round() as u32;
                        c.store_cells += 1;
                    }
                    Cell::Nectar(a) => {
                        c.nectar += a.round() as u32;
                        c.store_cells += 1;
                    }
                    Cell::Pollen(a) => {
                        c.pollen += a.round() as u32;
                        c.store_cells += 1;
                    }
                    Cell::Egg { .. } => c.eggs += 1,
                    Cell::Larva { .. } => c.larvae += 1,
                    Cell::Capped { .. } => c.capped += 1,
                }
            }
        }
        self.counts = c;
    }

    /// Capped honey on frame `fi`, in **units** — the sellable honey that frame
    /// holds. Uncapped nectar isn't sellable, so it's excluded.
    pub fn frame_honey(&self, fi: usize) -> u32 {
        self.frames.get(fi).map_or(0, |f| {
            f.cells.iter().map(|c| if c.is_honey() { c.amount() } else { 0.0 }).sum::<f32>().round()
                as u32
        })
    }

    /// Uncapped nectar on frame `fi`, in **units** — not sellable, and lost if
    /// the frame is harvested before it caps, so the panel can warn against
    /// harvesting a half-ripe frame.
    pub fn frame_nectar(&self, fi: usize) -> u32 {
        self.frames.get(fi).map_or(0, |f| {
            f.cells.iter().map(|c| if c.is_nectar() { c.amount() } else { 0.0 }).sum::<f32>().round()
                as u32
        })
    }

    /// Cut the honey out of frame `fi` as comb: every capped-honey cell drops
    /// back to bare foundation (the drawn comb leaves with the sale) and any
    /// leftover uncapped nectar goes with it. Returns how many honey **units**
    /// were sold, so the caller can pay proportionally.
    pub fn sell_comb_frame(&mut self, fi: usize) -> u32 {
        self.convert_frame_honey(fi, Cell::Bare)
    }

    /// Spin the honey out of frame `fi` with an extractor: every capped-honey
    /// cell empties to drawn comb (kept for the bees to refill) and any leftover
    /// uncapped nectar is spun out and lost with it. Returns how many honey
    /// **units** were extracted.
    pub fn extract_frame(&mut self, fi: usize) -> u32 {
        self.convert_frame_honey(fi, Cell::Comb)
    }

    /// Harvest frame `fi`: clear every capped-honey (and leftover nectar) cell to
    /// `to` and return the honey **units** taken (the payout basis). Harvesting
    /// takes the whole face, so leftover uncapped nectar is cleared too but never
    /// counted — it pays to wait for a frame to cap fully before harvesting. A
    /// frame with no capped honey is left untouched (returns 0), so an accidental
    /// harvest can't wipe a half-filled frame's nectar for nothing.
    fn convert_frame_honey(&mut self, fi: usize, to: Cell) -> u32 {
        let Some(frame) = self.frames.get_mut(fi) else {
            return 0;
        };
        let units: f32 = frame.cells.iter().map(|c| if c.is_honey() { c.amount() } else { 0.0 }).sum();
        if units < 0.5 {
            return 0;
        }
        for cell in frame.cells.iter_mut() {
            if cell.is_honey() || cell.is_nectar() {
                *cell = to;
            }
        }
        self.recount();
        units.round() as u32
    }
    /// changed), so loading such a save can't panic on out-of-range cell
    /// indexing. A mismatched frame is reset to bare comb of the right size.
    pub fn normalize_frames(&mut self) {
        self.sync_box_material();
        let mut changed = false;
        for f in &mut self.frames {
            let want = f.rows * FRAME_COLS;
            if f.cells.len() != want {
                f.cells = vec![Cell::Bare; want];
                changed = true;
            }
        }
        if changed {
            let last = self.frames.len().saturating_sub(1);
            self.selected_frame = self.selected_frame.min(last);
            self.queen_frame = self.queen_frame.min(last);
            self.queen_cell = (
                self.queen_cell.0.min(FRAME_COLS.saturating_sub(1)),
                self.queen_cell
                    .1
                    .min(self.frames[self.queen_frame].rows.saturating_sub(1)),
            );
            self.recount();
            self.reset_interior_anim();
        }
    }

    pub fn bees_foraging(&self) -> usize {
        self.bees
            .iter()
            .filter(|b| {
                matches!(
                    b.state,
                    BeeState::Traveling { .. } | BeeState::Gathering { .. }
                )
            })
            .count()
    }

    /// How many of the colony's bees are currently sitting on `tile` gathering.
    pub fn bees_on_tile(&self, tile: (i32, i32)) -> usize {
        self.bees
            .iter()
            .filter(|b| matches!(b.state, BeeState::Gathering { tile: t, .. } if t == tile))
            .count()
    }

    /// How many bees are currently flying out toward `tile` to forage it.
    pub fn bees_incoming(&self, tile: (i32, i32)) -> usize {
        self.bees
            .iter()
            .filter(|b| {
                matches!(
                    b.state,
                    BeeState::Traveling { purpose: Purpose::ToFlower { tile: t, .. }, .. } if t == tile
                )
            })
            .count()
    }

    pub fn population(&self) -> usize {
        self.bees.len()
    }

    /// How well-stocked the pollen store is, as a multiple of the colony's
    /// target buffer: `1.0` means exactly `POLLEN_TARGET_DAYS` of the current
    /// daily pollen burn is on hand, `<1` is short, `>1` is surplus. The daily
    /// burn is the nurses' ration for the open brood plus the adults' upkeep, so
    /// a broodless colony keeps only a small reserve and never targets a hoard.
    fn pollen_fill(&self) -> f32 {
        let larvae = self.counts.larvae as f32;
        let pop = self.bees.len() as f32;
        let daily =
            (larvae * NURSE_POLLEN_PER_LARVA_DAY + pop * ADULT_POLLEN_PER_BEE_DAY).max(1e-3);
        let target = (daily * POLLEN_TARGET_DAYS).max(1.0);
        self.counts.pollen as f32 / target
    }

    /// How well-stocked the food store (nectar + honey) is, as a multiple of the
    /// colony's target buffer of `FOOD_TARGET_DAYS` of daily food burn (adult
    /// feeding plus the nurses' carbohydrate ration).
    fn food_fill(&self) -> f32 {
        let pop = self.bees.len() as f32;
        let larvae = self.counts.larvae as f32;
        let daily = (pop * FEED_PER_BEE_DAY + larvae * NURSE_HONEY_PER_LARVA_DAY).max(1e-3);
        let target = (daily * FOOD_TARGET_DAYS).max(1.0);
        self.counts.food() as f32 / target
    }

    /// The pollen share of foraging effort the colony actually pursues right
    /// now. The season's "forage aim" slider is the resting bias; the colony
    /// then steers the split toward whichever store is the emptier *relative to
    /// its target buffer*. This reacts to both shortage and surplus: a pollen
    /// shortage against hungry brood recruits pollen foragers, while a pollen
    /// surplus (comb filling with beebread) backs pollen collection right off
    /// even when food is also comfortable — matching how a real colony throttles
    /// pollen foraging once its stores are full. `FORAGE_AUTO_STRENGTH` sets how
    /// hard the imbalance pulls the split away from the slider.
    pub fn effective_pollen_ratio(&self, season: Season) -> f32 {
        let base = self.settings.get(season).pollen_ratio;
        // Compare the two stores' fill in log space so a balanced colony sits at
        // the slider and only a large relative imbalance saturates the split.
        const EPS: f32 = 0.05;
        let drive = ((self.food_fill() + EPS) / (self.pollen_fill() + EPS)).ln();
        (base + FORAGE_AUTO_STRENGTH * drive).clamp(0.0, 1.0)
    }

    /// Cosmetic helper for the resource side-view: foragers in their final
    /// approach to `tile`, returned as `(s, seed)` where `s` climbs from 0
    /// (just entering the scene from off-screen) to 1 (about to land on a
    /// flower), and `seed` is a stable per-bee value so the drawn flight path
    /// doesn't jump between frames. Only bees within the last
    /// `SCENE_TRANSIT_TICKS` of their trip are included.
    pub fn bees_arriving(&self, tile: (i32, i32), tick: u64) -> Vec<(f32, u64)> {
        let mut out = Vec::new();
        for b in &self.bees {
            if let BeeState::Traveling {
                depart,
                arrive,
                purpose: Purpose::ToFlower { tile: t, .. },
                ..
            } = b.state
            {
                if t != tile {
                    continue;
                }
                let window = SCENE_TRANSIT_TICKS.min(arrive.saturating_sub(depart).max(1));
                let remaining = arrive.saturating_sub(tick);
                if remaining <= window {
                    let s = 1.0 - remaining as f32 / window as f32;
                    out.push((s.clamp(0.0, 1.0), b.born ^ (b.dies << 1)));
                }
            }
        }
        out
    }

    /// Cosmetic companion to `bees_arriving`: foragers that have just lifted off
    /// `tile` heading home, as `(s, seed)` with `s` climbing from 0 (leaving a
    /// flower) to 1 (gone off-scene). Only bees within the first
    /// `SCENE_TRANSIT_TICKS` after departure are included.
    pub fn bees_departing(&self, tile: (i32, i32), tick: u64) -> Vec<(f32, u64)> {
        let origin = Vec2::from(tile);
        let mut out = Vec::new();
        for b in &self.bees {
            if let BeeState::Traveling {
                from,
                depart,
                arrive,
                purpose: Purpose::ToHive,
                ..
            } = b.state
            {
                if from.dist(origin) > 0.75 {
                    continue;
                }
                let window = SCENE_TRANSIT_TICKS.min(arrive.saturating_sub(depart).max(1));
                let elapsed = tick.saturating_sub(depart);
                if elapsed <= window {
                    let s = elapsed as f32 / window as f32;
                    out.push((s.clamp(0.0, 1.0), b.born ^ (b.dies << 1)));
                }
            }
        }
        out
    }

    /// Identity seeds of the foragers currently sitting on `tile` gathering, in
    /// the same `b.born ^ (b.dies << 1)` form as `bees_arriving`/`bees_departing`
    /// use. The side-view seats each resting bee on the flower that seed maps to,
    /// so a forager lands, works, and lifts off from one and the same blossom
    /// instead of teleporting to a random spot when it heads home.
    pub fn bees_resting(&self, tile: (i32, i32)) -> Vec<u64> {
        self.bees
            .iter()
            .filter(|b| matches!(b.state, BeeState::Gathering { tile: t, .. } if t == tile))
            .map(|b| b.born ^ (b.dies << 1))
            .collect()
    }

    /// True when the internal nest temperature is above the brood's safe band.
    pub fn nest_overheating(&self) -> bool {
        self.hive_temp > BROOD_MAX
    }

    /// True when the brood core has fallen below its safe band and the cluster
    /// can no longer keep it warm — the point at which chilled brood is lost.
    pub fn nest_chilled(&self) -> bool {
        self.brood_temp < BROOD_MIN
    }

    /// Whether the colony is ready to throw a swarm: an overcrowded nest with
    /// nearly full comb and healthy stores, only in the growing seasons and not
    /// within the cooldown of the last swarm.
    /// Free laying room on the queen's brood frames: `(empty, capacity)` where
    /// empty counts cells she can still use (bare foundation or drawn-but-empty
    /// comb). When this dwindles the nest is honey-bound and she has nowhere to
    /// lay — the classic swarm trigger.
    fn brood_laying_room(&self) -> (u32, u32) {
        let hi = self.queen_frame_limit();
        let mut empty = 0u32;
        let mut cap = 0u32;
        for fi in 0..hi.min(self.frames.len()) {
            if is_brood_frame(fi) {
                cap += self.frames[fi].capacity() as u32;
                empty += self.frames[fi].count(|c| c.is_bare() || c.is_comb()) as u32;
            }
        }
        (empty, cap)
    }

    /// A colony swarms when it is both crowded (a dense adult population for the
    /// cavity it has) and honey-bound (the queen has almost no room left to
    /// lay), provided stores are good and it is spring or summer. Crowding
    /// scales with the number of boxes, so adding a super — or swapping in empty
    /// brood frames to relieve the binding — heads off the swarm.
    fn can_swarm(&self, tick: u64, season: Season) -> bool {
        if !matches!(season, Season::Spring | Season::Summer) {
            return false;
        }
        if tick.saturating_sub(self.last_swarm) < SWARM_COOLDOWN {
            return false;
        }
        let per_box = MAX_POP as f32 / MAX_BOXES as f32;
        let crowded =
            self.bees.len() as f32 >= self.boxes() as f32 * per_box * SWARM_CROWD_FRAC;
        let (room, cap) = self.brood_laying_room();
        let honey_bound = cap > 0 && (room as f32) <= cap as f32 * SWARM_LAY_ROOM_FRAC;
        let stores_ok = self.counts.food() >= SWARM_FOOD_FLOOR;
        crowded && honey_bound && stores_ok
    }

    /// How many Langstroth boxes are currently stacked on the hive.
    pub fn boxes(&self) -> usize {
        (self.frames.len() / FRAMES_PER_BOX).max(1)
    }

    /// The depth of box `box_i`, inferred from its frames' row count.
    pub fn box_kind(&self, box_i: usize) -> BoxKind {
        let fi = box_i * FRAMES_PER_BOX;
        let rows = self.frames.get(fi).map(|f| f.rows).unwrap_or(FRAME_ROWS);
        if rows == FRAME_ROWS_SHALLOW {
            BoxKind::Shallow
        } else {
            BoxKind::Deep
        }
    }

    /// The material of box `box_i` (falls back to pine if the parallel record
    /// is short, e.g. a save that predates per-box materials).
    pub fn box_material(&self, box_i: usize) -> Material {
        self.box_material.get(box_i).copied().unwrap_or_default()
    }

    /// Set the material of box `box_i` (a no-op if out of range). Used when a
    /// split's nucleus is fitted out with woodenware taken from the apiary.
    pub fn set_box_material(&mut self, box_i: usize, mat: Material) {
        if let Some(m) = self.box_material.get_mut(box_i) {
            *m = mat;
        }
    }

    /// Keep the per-box material record the same length as the box stack. New
    /// slots default to pine; this repairs any mismatch after a load.
    fn sync_box_material(&mut self) {
        let n = self.boxes();
        if self.box_material.len() != n {
            self.box_material.resize(n, Material::Pine);
        }
    }

    /// Stack another empty full-depth honey super on top (pine by default).
    /// Ergonomic default-material wrapper; the game builds boxes through the
    /// store-consuming `add_box_of`, so this is currently exercised by tests.
    #[allow(dead_code)]
    pub fn add_box(&mut self) -> bool {
        self.add_box_kind(BoxKind::Deep, Material::Pine)
    }

    /// Stack an empty shallow (half-height) super on top. It holds half the
    /// comb of a full box and, having less airspace, adds only half the
    /// cold-weather heating cost.
    #[allow(dead_code)]
    pub fn add_half_box(&mut self) -> bool {
        self.add_box_kind(BoxKind::Shallow, Material::Pine)
    }

    /// Stack a super of the given depth and material on top. Used by the
    /// purchase economy so the box's tier carries through to the heat model.
    pub fn add_box_of(&mut self, deep: bool, mat: Material) -> bool {
        let kind = if deep { BoxKind::Deep } else { BoxKind::Shallow };
        self.add_box_kind(kind, mat)
    }

    /// Stack another (empty) super of the given depth on top. Its frames start
    /// as bare undrawn comb the bees must build out. Returns false if already at
    /// the box limit.
    fn add_box_kind(&mut self, kind: BoxKind, mat: Material) -> bool {
        if self.boxes() >= MAX_BOXES {
            self.note(MsgLevel::Info, "Already at the maximum hive height");
            return false;
        }
        for _ in 0..FRAMES_PER_BOX {
            self.frames.push(Frame::with_rows(kind.rows()));
        }
        self.box_material.push(mat);
        self.recount();
        let depth = if kind == BoxKind::Shallow { "shallow" } else { "deep" };
        self.note(
            MsgLevel::Notice,
            format!(
                "Added a {} {depth} box \u{2014} hive is now {} high",
                mat.name(),
                self.boxes()
            ),
        );
        true
    }

    /// Remove the top box. Only allowed when it is the topmost super (never the
    /// brood box) and it holds no brood or stores, so nothing is thrown away.
    pub fn remove_box(&mut self) -> bool {
        if self.boxes() <= 1 {
            self.note(MsgLevel::Info, "Can't remove the brood box");
            return false;
        }
        let start = self.frames.len() - FRAMES_PER_BOX;
        let occupied = self.frames[start..].iter().any(|f| {
            f.count(|c| c.is_brood() || c.is_store()) > 0
        });
        if occupied {
            self.note(MsgLevel::Info, "Top box still has brood or stores");
            return false;
        }
        self.frames.truncate(start);
        self.box_material.pop();
        let last = self.frames.len() - 1;
        // Fix up everything that could still be pointing at a frame in the box
        // we just removed, or the panic below strikes the next time an interior
        // bee (or the queen) tries to index its now-missing frame.
        if self.selected_frame > last {
            self.selected_frame = last;
        }
        self.hall_bees.retain(|b| b.frame <= last);
        self.work_spots.retain(|w| w.frame <= last);
        if self.queen_frame > last {
            self.queen_frame = last;
        }
        let qrows = self.frames[self.queen_frame].rows;
        self.queen_cell = (
            self.queen_cell.0.min(FRAME_COLS - 1),
            self.queen_cell.1.min(qrows.saturating_sub(1)),
        );
        // An excluder can only sit below the top box; drop it if the box it
        // capped has just been removed.
        if let Some(p) = self.queen_excluder {
            if p + 1 >= self.boxes() {
                self.queen_excluder = None;
            }
        }
        self.recount();
        self.note(
            MsgLevel::Notice,
            format!("Removed the top box \u{2014} hive is now {} high", self.boxes()),
        );
        true
    }

    // --- cell placement helpers ------------------------------------------

    fn frame_order(&self, role: FrameRole) -> Vec<usize> {
        let n = self.frames.len();
        let mut order: Vec<usize> = (0..n).filter(|&fi| frame_role(fi) == role).collect();
        for fi in 0..n {
            if !order.contains(&fi) {
                order.push(fi);
            }
        }
        order
    }

    /// The centre point of frame `fi`, accounting for its (possibly shallow)
    /// height. Cells are ~twice as tall as wide, so the vertical axis is scaled
    /// when measuring distances.
    fn frame_center(&self, fi: usize) -> (f32, f32) {
        (FRAME_COLS as f32 / 2.0, self.frames[fi].rows as f32 / 2.0)
    }

    /// Honey/nectar are packed from the outside in: lower boxes before supers,
    /// outer frames before inner ones, so stores build a rim around the nest.
    fn honey_store_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.frames.len())
            .filter(|&fi| frame_role(fi) == FrameRole::Honey)
            .collect();
        order.sort_by(|&a, &b| {
            frame_box(a)
                .cmp(&frame_box(b))
                .then(frame_outerness(b).total_cmp(&frame_outerness(a)))
        });
        order
    }

    /// Pollen is stored right against the brood so nurse bees can reach it: the
    /// pollen band beside the nest first, then the fringes of the brood frames,
    /// then anywhere else with spare comb.
    /// Weighted distance of a cell from the brood-nest centre, measured *across*
    /// frames so the queen's brood grows as one rounded ball spanning several
    /// frames rather than packing one frame solid before spilling to the next.
    /// Adjacent frames sit `FRAME_GAP` cell-widths apart in the stack, and rows
    /// count double because comb cells are about twice as tall as they are wide.
    /// Boxes above the brood box (higher `fi`) fall naturally further out, so
    /// she fills the brood box before climbing.
    fn nest_dist(&self, fi: usize, x: usize, y: usize) -> f32 {
        let center_frame = BROOD_FRAMES.iter().sum::<usize>() as f32 / BROOD_FRAMES.len() as f32;
        let (cx, cy) = self.frame_center(fi);
        let df = (fi as f32 - center_frame) * FRAME_GAP;
        let dx = x as f32 - cx;
        let dy = (y as f32 - cy) * 2.0;
        (df * df + dx * dx + dy * dy).sqrt()
    }

    /// The brood ball's outer radius: the greatest `nest_dist` of any brood
    /// cell. Pollen is stored just beyond this so it wraps the ball as a band
    /// rather than invading the central cells the queen needs to lay in.
    fn brood_radius(&self) -> f32 {
        let mut r = 0.0f32;
        for fi in 0..self.frames.len() {
            let rows = self.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if self.frames[fi].get(x, y).is_brood() {
                        r = r.max(self.nest_dist(fi, x, y));
                    }
                }
            }
        }
        r
    }

    /// Nearest empty drawn-comb cell in `fi` to a point, if any.
    fn nearest_comb(&self, fi: usize, near: (f32, f32)) -> Option<(usize, usize)> {
        let rows = self.frames[fi].rows;
        let mut best: Option<((usize, usize), f32)> = None;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                if self.frames[fi].get(x, y).is_comb() {
                    let dx = x as f32 - near.0;
                    let dy = (y as f32 - near.1) * 2.0;
                    let d = dx * dx + dy * dy;
                    if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                        best = Some(((x, y), d));
                    }
                }
            }
        }
        best.map(|(p, _)| p)
    }

    /// Store one unit of a resource using the colony's frame preferences.
    /// Returns whether a cell was available.
    fn store_unit(&mut self, kind: Resource) -> bool {
        match kind {
            Resource::Pollen => self.store_pollen_unit(self.brood_radius()),
            _ => self.store_food_unit(),
        }
    }

    /// Drop one unit of `kind` (nectar or pollen) into cell `(fi, x, y)`, which
    /// must be empty comb or a not-yet-full store cell of that same kind: tops
    /// the cell up toward `CELL_UNITS`, opening fresh comb into a one-unit cell
    /// when it started empty. Keeps the tallies in step.
    fn deposit_cell(&mut self, fi: usize, x: usize, y: usize, kind: Resource) {
        let c = self.frames[fi].get(x, y);
        if c.is_comb() {
            self.counts.store_cells += 1;
            self.counts.comb = self.counts.comb.saturating_sub(1);
        }
        let amt = (c.amount() + 1.0).min(CELL_UNITS);
        match kind {
            Resource::Pollen => {
                self.frames[fi].set(x, y, Cell::Pollen(amt));
                self.counts.pollen += 1;
            }
            _ => {
                self.frames[fi].set(x, y, Cell::Nectar(amt));
                self.counts.nectar += 1;
            }
        }
    }

    /// Draw one unit out of the store cell `(fi, x, y)`, emptying it back to
    /// drawn comb when the last unit leaves. Keeps the tallies in step.
    fn withdraw_cell(&mut self, fi: usize, x: usize, y: usize) {
        let c = self.frames[fi].get(x, y);
        match c {
            Cell::Honey(_) => self.counts.honey = self.counts.honey.saturating_sub(1),
            Cell::Nectar(_) => self.counts.nectar = self.counts.nectar.saturating_sub(1),
            Cell::Pollen(_) => self.counts.pollen = self.counts.pollen.saturating_sub(1),
            _ => return,
        }
        let amt = c.amount() - 1.0;
        if amt <= 0.5 {
            self.frames[fi].set(x, y, Cell::Comb);
            self.counts.store_cells = self.counts.store_cells.saturating_sub(1);
            self.counts.comb += 1;
        } else {
            let cell = match c {
                Cell::Honey(_) => Cell::Honey(amt),
                Cell::Nectar(_) => Cell::Nectar(amt),
                _ => Cell::Pollen(amt),
            };
            self.frames[fi].set(x, y, cell);
        }
    }

    /// Store one unit of pollen as a band wrapping the brood ball. A part-full
    /// pollen cell already sitting in the band is topped up first (so cells fill
    /// solid rather than smearing thin); otherwise the empty comb with the
    /// smallest `nest_dist` at or beyond the brood radius `r` is opened, hugging
    /// the outside of the nest without claiming the central cells the queen lays
    /// in. If the whole ball is packed it falls back to the innermost spare cell.
    fn store_pollen_unit(&mut self, r: f32) -> bool {
        let mut band_partial: Option<(usize, usize, usize, f32)> = None;
        let mut any_partial: Option<(usize, usize, usize, f32)> = None;
        let mut band_comb: Option<(usize, usize, usize, f32)> = None;
        let mut any_comb: Option<(usize, usize, usize, f32)> = None;
        for fi in 0..self.frames.len() {
            let rows = self.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    let c = self.frames[fi].get(x, y);
                    let d = self.nest_dist(fi, x, y);
                    if c.is_pollen() && c.amount() < CELL_UNITS {
                        if any_partial.map(|(_, _, _, bd)| d < bd).unwrap_or(true) {
                            any_partial = Some((fi, x, y, d));
                        }
                        if d + 1e-3 >= r && band_partial.map(|(_, _, _, bd)| d < bd).unwrap_or(true) {
                            band_partial = Some((fi, x, y, d));
                        }
                    } else if c.is_comb() {
                        if any_comb.map(|(_, _, _, bd)| d < bd).unwrap_or(true) {
                            any_comb = Some((fi, x, y, d));
                        }
                        if d + 1e-3 >= r && band_comb.map(|(_, _, _, bd)| d < bd).unwrap_or(true) {
                            band_comb = Some((fi, x, y, d));
                        }
                    }
                }
            }
        }
        if let Some((fi, x, y, _)) = band_partial.or(band_comb).or(any_partial).or(any_comb) {
            self.deposit_cell(fi, x, y, Resource::Pollen);
            return true;
        }
        false
    }

    /// The cell in frame `fi` to drop the next nectar unit into: the part-full
    /// nectar cell furthest from the frame centre (topped up so cells complete),
    /// else the outermost empty comb.
    fn fillable_nectar_cell(&self, fi: usize) -> Option<(usize, usize)> {
        let rows = self.frames[fi].rows;
        let (cx, cy) = self.frame_center(fi);
        let mut best_partial: Option<((usize, usize), f32)> = None;
        let mut best_comb: Option<((usize, usize), f32)> = None;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                let c = self.frames[fi].get(x, y);
                let dx = x as f32 - cx;
                let dy = (y as f32 - cy) * 2.0;
                let d = dx * dx + dy * dy;
                if c.is_nectar() && c.amount() < CELL_UNITS {
                    if best_partial.map(|(_, bd)| d > bd).unwrap_or(true) {
                        best_partial = Some(((x, y), d));
                    }
                } else if c.is_comb() && best_comb.map(|(_, bd)| d > bd).unwrap_or(true) {
                    best_comb = Some(((x, y), d));
                }
            }
        }
        best_partial.or(best_comb).map(|(p, _)| p)
    }

    /// Store one unit of nectar, packing the honey frames from the outside in
    /// and only spilling into any spare comb once they are full.
    fn store_food_unit(&mut self) -> bool {
        for fi in self.honey_store_order() {
            if let Some((x, y)) = self.fillable_nectar_cell(fi) {
                self.deposit_cell(fi, x, y, Resource::Nectar);
                return true;
            }
        }
        // Overflow: the honey frames are full, so spill nectar into any spare
        // drawn comb anywhere in the hive (brood/pollen fringes), filling from
        // the outside in. Only empty comb / part-full nectar is used, so brood
        // and existing stores are never disturbed.
        for fi in 0..self.frames.len() {
            if let Some((x, y)) = self.fillable_nectar_cell(fi) {
                self.deposit_cell(fi, x, y, Resource::Nectar);
                return true;
            }
        }
        false
    }

    /// Store `n` units, returning how many were actually placed. For pollen the
    /// brood radius is computed once up front (adding pollen never grows it), so
    /// a whole delivery bands the nest without rescanning per cell.
    fn store(&mut self, kind: Resource, n: u32) -> u32 {
        let mut placed = 0;
        let pollen_r = if matches!(kind, Resource::Pollen) {
            self.brood_radius()
        } else {
            0.0
        };
        for _ in 0..n {
            let ok = match kind {
                Resource::Pollen => self.store_pollen_unit(pollen_r),
                _ => self.store_unit(kind),
            };
            if ok {
                placed += 1;
            } else {
                break;
            }
        }
        placed
    }

    /// Consume one unit of food (nectar first, then honey). Returns success.
    fn take_food(&mut self) -> bool {
        let order = self.frame_order(FrameRole::Honey);
        for &fi in &order {
            let rows = self.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if self.frames[fi].get(x, y).is_nectar() {
                        self.withdraw_cell(fi, x, y);
                        return true;
                    }
                }
            }
        }
        // No fresh nectar: fall back to capped honey.
        for fi in 0..self.frames.len() {
            let rows = self.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if self.frames[fi].get(x, y).is_honey() {
                        self.withdraw_cell(fi, x, y);
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Consume one unit of food from the centre of the nest outward — the
    /// winter pattern. The overwintering cluster sits over the brood nest and
    /// eats the stores nearest it first, so a cavity opens in the middle of the
    /// comb ready for the queen to lay into come spring (mirroring `lay_egg`'s
    /// centre-out order). Fresh nectar is nudged ahead of capped honey.
    fn take_food_centre(&mut self) -> bool {
        let qf = self.queen_frame as f32;
        let mut best: Option<(usize, usize, usize, bool, f32)> = None;
        for fi in 0..self.frames.len() {
            let (cx, cy) = self.frame_center(fi);
            // Frames sit a comb-width apart, so weight cross-frame distance:
            // the cluster empties the frame it is on before reaching sideways.
            let fdx = (fi as f32 - qf) * FRAME_COLS as f32 * 0.5;
            let rows = self.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    let c = self.frames[fi].get(x, y);
                    let is_honey = c.is_honey();
                    if !c.is_nectar() && !is_honey {
                        continue;
                    }
                    let dx = (x as f32 - cx) + fdx;
                    let dy = (y as f32 - cy) * 2.0;
                    let bias = if is_honey { 16.0 } else { 0.0 };
                    let d = dx * dx + dy * dy + bias;
                    if best.map(|(_, _, _, _, bd)| d < bd).unwrap_or(true) {
                        best = Some((fi, x, y, is_honey, d));
                    }
                }
            }
        }
        if let Some((fi, x, y, _, _)) = best {
            self.withdraw_cell(fi, x, y);
            return true;
        }
        false
    }

    fn take_pollen(&mut self) -> bool {
        let order = self.frame_order(FrameRole::Pollen);
        for &fi in &order {
            let rows = self.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if self.frames[fi].get(x, y).is_pollen() {
                        self.withdraw_cell(fi, x, y);
                        return true;
                    }
                }
            }
        }
        false
    }

    /// The queen lays an egg in the innermost empty comb of the whole reachable
    /// nest — the empty cell with the smallest `nest_dist`, measured across
    /// frames — so the brood grows as one rounded ball spreading outward (and
    /// up, below any excluder) instead of filling one frame before the next. If
    /// the centre is packed she keeps moving out until she finds room, so she is
    /// never truly space-bound while any comb is free. Needs pollen on hand to
    /// feed the coming larva.
    fn lay_egg(&mut self) -> bool {
        let hi = self.queen_frame_limit();
        let mut best: Option<(usize, usize, usize, f32)> = None;
        for fi in 0..hi {
            let rows = self.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if self.frames[fi].get(x, y).is_comb() {
                        let d = self.nest_dist(fi, x, y);
                        if best.map(|(_, _, _, bd)| d < bd).unwrap_or(true) {
                            best = Some((fi, x, y, d));
                        }
                    }
                }
            }
        }
        if let Some((fi, x, y, _)) = best {
            if self.counts.pollen == 0 || !self.take_pollen() {
                return false; // no nurse food
            }
            self.frames[fi].set(x, y, Cell::Egg { age: 0 });
            self.counts.comb = self.counts.comb.saturating_sub(1);
            self.counts.eggs += 1;
            self.queen_frame = fi;
            self.queen_cell = (x, y);
            return true;
        }
        false
    }

    /// Cap full nectar cells into honey, spending a unit `budget`. A cell is
    /// only ripened once it is filled to `CELL_UNITS` (bees dehydrate and cap a
    /// cell as a whole), and capping it spends that many units of budget, so the
    /// units-per-day ripening rate is unchanged by the cell payload. Returns the
    /// budget actually spent so the caller can carry the remainder — otherwise a
    /// per-step budget smaller than a full cell would be silently thrown away
    /// and nectar would never cap.
    fn ripen(&mut self, budget: f32) -> f32 {
        let mut left = budget;
        for fi in 0..self.frames.len() {
            if left < CELL_UNITS - 0.5 {
                break;
            }
            let rows = self.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if left < CELL_UNITS - 0.5 {
                        break;
                    }
                    let c = self.frames[fi].get(x, y);
                    if c.is_nectar() && c.amount() >= CELL_UNITS - 0.5 {
                        let amt = c.amount();
                        self.frames[fi].set(x, y, Cell::Honey(amt));
                        let u = amt.round() as u32;
                        self.counts.nectar = self.counts.nectar.saturating_sub(u);
                        self.counts.honey += u;
                        left -= amt;
                    }
                }
            }
        }
        budget - left
    }

    /// Fraction of box `box_i`'s cells that have comb drawn (empty or filled).
    fn box_drawn_frac(&self, box_i: usize) -> f32 {
        let start = box_i * FRAMES_PER_BOX;
        let end = (start + FRAMES_PER_BOX).min(self.frames.len());
        let mut drawn = 0usize;
        let mut cap = 0usize;
        for fi in start..end {
            cap += self.frames[fi].capacity();
            drawn += self.frames[fi].count(|c| !c.is_bare());
        }
        if cap == 0 {
            0.0
        } else {
            drawn as f32 / cap as f32
        }
    }

    /// The next bare cell to draw comb into within `fi`: comb always attaches to
    /// something solid, so a cell is only buildable if it lies on a frame edge
    /// (comb hangs from the top bar and sides) or touches comb that already
    /// exists. Of those, the one nearest the frame centre is chosen so the sheet
    /// grows inwards and gaps get filled.
    fn build_target(&self, fi: usize) -> Option<(usize, usize)> {
        let rows = self.frames[fi].rows;
        let frame = &self.frames[fi];
        let (cx, cy) = self.frame_center(fi);
        let mut best: Option<((usize, usize), f32)> = None;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                if !frame.get(x, y).is_bare() {
                    continue;
                }
                let on_edge = x == 0 || y == 0 || x == FRAME_COLS - 1 || y == rows - 1;
                let buildable = on_edge || {
                    let mut touches = false;
                    for (dx, dy) in [
                        (-1i32, 0i32),
                        (1, 0),
                        (0, -1),
                        (0, 1),
                        (-1, -1),
                        (1, -1),
                        (-1, 1),
                        (1, 1),
                    ] {
                        let nx = x as i32 + dx;
                        let ny = y as i32 + dy;
                        if nx >= 0
                            && ny >= 0
                            && (nx as usize) < FRAME_COLS
                            && (ny as usize) < rows
                            && !frame.get(nx as usize, ny as usize).is_bare()
                        {
                            touches = true;
                            break;
                        }
                    }
                    touches
                };
                if !buildable {
                    continue;
                }
                let dx = x as f32 - cx;
                let dy = (y as f32 - cy) * 2.0;
                let d = dx * dx + dy * dy;
                if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                    best = Some(((x, y), d));
                }
            }
        }
        best.map(|(p, _)| p)
    }

    /// Draw one bare cell into empty comb. Builders finish the nest before
    /// running ahead: a super is only worked once the box below it is mostly
    /// drawn, and within a box the central frames are built out first.
    fn build_one(&mut self) -> bool {
        let boxes = self.boxes();
        for box_i in 0..boxes {
            if box_i > 0 && self.box_drawn_frac(box_i - 1) < BOX_BUILD_THRESHOLD {
                continue;
            }
            let start = box_i * FRAMES_PER_BOX;
            let end = (start + FRAMES_PER_BOX).min(self.frames.len());
            let mut frames: Vec<usize> = (start..end).collect();
            frames.sort_by(|&a, &b| frame_outerness(a).total_cmp(&frame_outerness(b)));
            for fi in frames {
                if let Some((x, y)) = self.build_target(fi) {
                    self.frames[fi].set(x, y, Cell::Comb);
                    self.counts.bare = self.counts.bare.saturating_sub(1);
                    self.counts.comb += 1;
                    return true;
                }
            }
        }
        false
    }

    /// Overheating kills developing brood: up to `n` cells revert to empty comb,
    /// youngest first (eggs die before larvae, which die before capped pupae, as
    /// unsealed brood is the most heat-sensitive). Returns the number lost.
    fn kill_brood(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let mut left = n;
        let mut lost = 0;
        for stage in 0u8..3 {
            for fi in 0..self.frames.len() {
                let len = self.frames[fi].cells.len();
                for i in 0..len {
                    if left == 0 {
                        return lost;
                    }
                    let hit = matches!(
                        (stage, self.frames[fi].cells[i]),
                        (0, Cell::Egg { .. }) | (1, Cell::Larva { .. }) | (2, Cell::Capped { .. })
                    );
                    if hit {
                        self.frames[fi].cells[i] = Cell::Comb;
                        match stage {
                            0 => self.counts.eggs = self.counts.eggs.saturating_sub(1),
                            1 => self.counts.larvae = self.counts.larvae.saturating_sub(1),
                            _ => self.counts.capped = self.counts.capped.saturating_sub(1),
                        }
                        self.counts.comb += 1;
                        left -= 1;
                        lost += 1;
                    }
                }
            }
        }
        lost
    }

    /// Cull `n` open larvae (starved brood), returning how many were lost.
    /// Only larvae are fed by nurses, so only larvae starve.
    fn kill_larvae(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let mut left = n;
        let mut lost = 0;
        for fi in 0..self.frames.len() {
            let len = self.frames[fi].cells.len();
            for i in 0..len {
                if left == 0 {
                    return lost;
                }
                if matches!(self.frames[fi].cells[i], Cell::Larva { .. }) {
                    self.frames[fi].cells[i] = Cell::Comb;
                    self.counts.larvae = self.counts.larvae.saturating_sub(1);
                    self.counts.comb += 1;
                    left -= 1;
                    lost += 1;
                }
            }
        }
        lost
    }

    // --- per-tick simulation ---------------------------------------------

    /// The colony's internal economy: brood, laying, building, ripening and
    /// feeding. Runs every tick (cheap; heavy work is on a coarse schedule) so
    /// the hive stays alive whether or not the player is watching it. `temp` is
    /// the current outside temperature in °C, driving water use for cooling.
    pub fn economy_step(&mut self, clock: &Clock, temp: f32, rng: &mut impl Rng) {
        let tick = clock.tick;
        self.now = tick;
        // Bees die of old age.
        self.bees.retain(|b| tick < b.dies);

        if tick % ECON_INTERVAL != 0 {
            return;
        }

        // Colony behaviour follows the settings the player chose for the season.
        let cfg = *self.settings.get(clock.season());

        // Advance brood; emerge adults.
        let mut emerged = 0u32;
        for fi in 0..self.frames.len() {
            for ci in 0..self.frames[fi].cells.len() {
                let cell = self.frames[fi].cells[ci];
                let new = match cell {
                    Cell::Egg { age } => {
                        let a = age + ECON_INTERVAL as u32;
                        if a >= EGG_TICKS {
                            Some(Cell::Larva { age: 0 })
                        } else {
                            Some(Cell::Egg { age: a })
                        }
                    }
                    Cell::Larva { age } => {
                        let a = age + ECON_INTERVAL as u32;
                        if a >= LARVA_TICKS {
                            Some(Cell::Capped { age: 0 })
                        } else {
                            Some(Cell::Larva { age: a })
                        }
                    }
                    Cell::Capped { age } => {
                        let a = age + ECON_INTERVAL as u32;
                        if a >= CAPPED_TICKS {
                            emerged += 1;
                            Some(Cell::Comb)
                        } else {
                            Some(Cell::Capped { age: a })
                        }
                    }
                    _ => None,
                };
                if let Some(n) = new {
                    self.frames[fi].cells[ci] = n;
                }
            }
        }
        self.recount();

        // New adult bees.
        let center: Vec2 = self.pos.into();
        for _ in 0..emerged {
            if self.bees.len() >= MAX_POP {
                break;
            }
            let lifespan = birth_lifespan(clock.season(), rng);
            self.bees.push(Bee {
                pos: center,
                state: BeeState::InHive { until: tick },
                carry: 0.0,
                carry_kind: Resource::Nectar,
                born: tick,
                dies: tick + lifespan,
            });
        }

        let dt_days = ECON_INTERVAL as f32 / TICKS_PER_DAY as f32;
        let pop = self.bees.len() as f32;

        // A freshly split colony is queenless: no laying until a new queen
        // starts (or the player buys one), when we clear the flag and note it.
        if self.queenless_until.is_some_and(|until| tick >= until) {
            self.queenless_until = None;
            self.note(MsgLevel::Notice, "A new queen has begun laying");
        }

        // Queen lays eggs (only while the colony is queenright).
        if self.queenless_until.is_none() {
            self.lay_debt += MAX_EGGS_DAY * cfg.egg_rate.clamp(0.0, 1.0) * dt_days;
            while self.lay_debt >= 1.0 {
                if self.lay_egg() {
                    self.lay_debt -= 1.0;
                } else {
                    self.lay_debt = 0.0;
                    break;
                }
            }
        } else {
            self.lay_debt = 0.0;
        }

        // Ripen nectar into honey. Only full nectar cells cap, so the budget is
        // carried between steps (a full cell takes several units of budget) and
        // clamped so a long nectar-poor spell can't bank unlimited ripening.
        self.ripen_acc += (1.0 + pop / 40.0) * dt_days * 10.0;
        self.ripen_acc = self.ripen_acc.min(CELL_UNITS * 64.0);
        if self.ripen_acc >= CELL_UNITS - 0.5 {
            let spent = self.ripen(self.ripen_acc);
            self.ripen_acc -= spent;
        }

        // Draw new comb from house-bee effort (costs food). The indoor pool
        // only works toward the season's target of empty drawn comb: once that
        // many cells are already empty and waiting, they stop so no honey is
        // wasted on comb the colony doesn't need, and instead spend their time
        // receiving forage. Idle building banks no effort for later.
        let total_cells: f32 = self.frames.iter().map(|f| f.capacity()).sum::<usize>() as f32;
        let target_empty = (cfg.target_empty.clamp(0.0, 1.0) * total_cells) as u32;
        let want_build = self.counts.bare > 0 && self.counts.comb < target_empty;
        if want_build {
            let builders = pop * cfg.house_frac();
            self.build_debt += builders * BUILD_PER_BUILDER_DAY * dt_days;
        } else {
            self.build_debt = 0.0;
        }
        while self.build_debt >= 1.0 {
            if self.counts.bare == 0 || self.counts.comb >= target_empty {
                self.build_debt = 0.0;
                break;
            }
            if !self.build_one() {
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
        while self.feed_debt >= 1.0 {
            let ate = if winter { self.take_food_centre() } else { self.take_food() };
            if ate {
                self.feed_debt -= 1.0;
            } else {
                self.note(MsgLevel::Alert, "Starving! Stores empty");
                self.feed_debt = 0.0;
                break;
            }
        }

        // Nurse feeding: house bees feed the open larvae a daily ration of
        // pollen (protein) and honey (carbohydrate). This is the colony's main
        // ongoing pollen draw, so a thin pollen flow now genuinely bites. Larvae
        // the nurses can't provision with pollen starve and are pulled out.
        let larvae = self.counts.larvae as f32;
        self.nurse_food_debt += larvae * NURSE_HONEY_PER_LARVA_DAY * dt_days;
        while self.nurse_food_debt >= 1.0 {
            if self.take_food() {
                self.nurse_food_debt -= 1.0;
            } else {
                break;
            }
        }
        self.nurse_pollen_debt += larvae * NURSE_POLLEN_PER_LARVA_DAY * dt_days;
        let mut pollen_short = false;
        while self.nurse_pollen_debt >= 1.0 {
            if self.take_pollen() {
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
                if self.kill_larvae(starved) > 0 {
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
                if self.kill_brood(n) > 0 {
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
                self.bees.truncate(keep);
                self.last_swarm = tick;
                self.swarms_issued += 1;
                self.note(
                    MsgLevel::Alert,
                    format!("Swarm issued \u{2014} {leaving} bees left with the queen"),
                );
            }
        }
    }
    /// every tick so the world keeps living whatever view the player is in.
    ///
    /// `flight_mul` (weather-driven) scales flight speed — a headwind slows
    /// bees down; `scout_mul` scales how far scouts range — fog closes in.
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
                    bee.pos = from.lerp(to, t);
                    if let Some(fk) = world.reveal(bee.pos.x as i32, bee.pos.y as i32) {
                        discoveries.push(fk);
                    }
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
                                        if dx * dx + dy * dy <= 9 {
                                            if let Some(fk) = world.reveal(
                                                bee.pos.x as i32 + dx,
                                                bee.pos.y as i32 + dy,
                                            ) {
                                                discoveries.push(fk);
                                            }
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

    /// Simplified, purely-cosmetic in-hive traffic + queen, animated while the
    /// player is inside the hive. Hall bees mirror the foraging going on in the
    /// overworld (bees walking in to stash a load, or leaving to forage); the
    /// actual stores are owned by `forage_step`.
    pub fn interior_step(&mut self, clock: &Clock, forage_factor: f32, rng: &mut impl Rng) {
        let tick = clock.tick;
        let sel = self.selected_frame;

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
        let pull = self.cluster_pull();
        if tick % 3 == 0 {
            let qrows = self.frames[self.queen_frame].rows;
            let mut qx = self.queen_cell.0 as f32 + rng.random_range(-1.0..=1.0);
            let mut qy = self.queen_cell.1 as f32 + rng.random_range(-1.0..=1.0);
            if pull > 0.3 {
                if let Some((bx, by)) = self.brood_centroid(self.queen_frame) {
                    qx += (bx - qx) * 0.5 * pull;
                    qy += (by - qy) * 0.5 * pull;
                }
            }
            let qx = (qx.round() as i32).clamp(1, FRAME_COLS as i32 - 2);
            let qy = (qy.round() as i32).clamp(1, qrows as i32 - 2);
            self.queen_cell = (qx as usize, qy as usize);
        }
        // Occasionally she strolls to a neighbouring frame, but never crosses a
        // queen excluder. In the cold she instead edges back toward the brood
        // nest and stays put once she is on it.
        if tick % 30 == 0 {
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
            self.queen_frame = nf;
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
        for i in 0..len {
            let old = self.snap[i];
            let new = self.frames[sel].cells[i];
            if old.category() == new.category() {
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

    /// Whether a cell change is one a bee visibly works at (building comb,
    /// storing food, laying, ripening, or capping brood) versus a silent change
    /// like consumption or emergence.
    fn work_worthy(old: Cell, new: Cell) -> bool {
        matches!(
            (old, new),
            (Cell::Bare, Cell::Comb)
                | (Cell::Comb, Cell::Honey(_))
                | (Cell::Comb, Cell::Nectar(_))
                | (Cell::Comb, Cell::Pollen(_))
                | (Cell::Comb, Cell::Egg { .. })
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
        if pull > 0.3 {
            if let Some((bx, by)) = self.brood_centroid(b.frame) {
                nx = (nx + (bx - nx) * 0.5 * pull).clamp(0.5, FRAME_COLS as f32 - 1.5);
                ny = (ny + (by - ny) * 0.5 * pull).clamp(0.5, rows - 1.5);
            }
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
        if pull > 0.3 {
            if let Some((bx, by)) = self.brood_centroid(frame) {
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

    /// One past the highest frame index the queen may occupy, given the
    /// excluder. Without an excluder she may roam the whole stack.
    fn queen_frame_limit(&self) -> usize {
        let top_box = self
            .queen_excluder
            .unwrap_or(self.boxes().saturating_sub(1));
        ((top_box + 1) * FRAMES_PER_BOX)
            .min(self.frames.len())
            .max(1)
    }

    /// Swap the contents of two frames, letting the player reorganise the nest
    /// (e.g. lift an empty drawn frame into the brood box to open lay room, or
    /// shift honey-bound frames up into a super). The queen and the current
    /// selection follow their frame so tracking stays intuitive. Frames of
    /// different depth (a shallow super frame vs. a deep brood frame) can't
    /// share a slot, so those swaps are refused.
    /// Returns `true` if the swap happened, `false` if it was refused (out of
    /// range or a depth mismatch) so the caller can report the outcome
    /// accurately.
    pub fn swap_frames(&mut self, a: usize, b: usize) -> bool {
        if a == b || a >= self.frames.len() || b >= self.frames.len() {
            return false;
        }
        if self.frames[a].rows != self.frames[b].rows {
            self.note(MsgLevel::Info, "Frames of different depth can't swap slots");
            return false;
        }
        self.frames.swap(a, b);
        // Keep the queen with her comb, and move the viewer to the destination
        // so the result of the move is on screen.
        if self.queen_frame == a {
            self.queen_frame = b;
        } else if self.queen_frame == b {
            self.queen_frame = a;
        }
        self.selected_frame = b;
        self.recount();
        self.reset_interior_anim();
        true
    }

    /// Move the frame selection within the stacked side-view. `dx` steps
    /// between frames within the current box (clamped to the box); `dy` steps
    /// between boxes, keeping the same frame position. `dy > 0` moves up the
    /// stack (toward the supers), matching how the view is drawn.
    pub fn select_frame_dir(&mut self, dx: i32, dy: i32) {
        let fpb = FRAMES_PER_BOX as i32;
        let boxes = self.boxes() as i32;
        let cur = self.selected_frame as i32;
        let mut box_i = cur / fpb;
        let mut pos = cur % fpb;
        if dx != 0 {
            pos = (pos + dx).clamp(0, fpb - 1);
        }
        if dy != 0 {
            box_i = (box_i + dy).clamp(0, boxes - 1);
        }
        let idx = (box_i * fpb + pos).clamp(0, self.frames.len() as i32 - 1) as usize;
        self.selected_frame = idx;
    }

    /// Place or remove a queen excluder at the top of the box that currently
    /// holds the selected frame. Placing one confines the queen to the boxes at
    /// or below it; toggling the same spot removes it.
    pub fn toggle_excluder(&mut self) {
        if self.boxes() < 2 {
            self.note(MsgLevel::Info, "Need a second box to fit an excluder");
            return;
        }
        // The excluder sits above a box, so it can cap boxes 0..=boxes-2.
        let sel_box = self.selected_frame / FRAMES_PER_BOX;
        let pos = sel_box.min(self.boxes() - 2);
        if self.queen_excluder == Some(pos) {
            self.queen_excluder = None;
            self.note(MsgLevel::Notice, "Queen excluder removed");
        } else {
            self.queen_excluder = Some(pos);
            // If the queen was above the new excluder, drop her back into the
            // brood nest below it.
            let hi = self.queen_frame_limit();
            if self.queen_frame >= hi {
                self.queen_frame = BROOD_FRAMES[0];
                self.queen_cell = (FRAME_COLS / 2, FRAME_ROWS / 2);
            }
            self.note(
                MsgLevel::Notice,
                format!("Queen excluder set above box {}", pos + 1),
            );
        }
    }

    /// Decide what an idle bee does next, based on the colony's role mix. A bee
    /// takes on a fresh job each trip (cheap: one dice roll, no per-bee role
    /// bookkeeping). Builder and house bees stay inside; their work is handled
    /// in `economy_step` and by the unload capacity respectively.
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
            if !self.known_flowers.is_empty() {
                if let Some((tile, kind)) =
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
            if water_have < WATER_RESERVE_CAP {
                if let Some(tile) = self.water_source {
                    if pos.dist(tile.into()) <= max_out_dist {
                        return travel(
                            pos,
                            tile.into(),
                            tick,
                            flight_speed,
                            Purpose::ToWater { tile },
                        );
                    }
                }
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
                } else if !want_pollen && f.has_nectar() {
                    Some(Resource::Nectar)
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
mod tests {
    use super::*;
    use crate::sim::interior::{FRAME_COLS, is_honey_frame};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    fn draw_all_comb(hive: &mut Hive) {
        for f in &mut hive.frames {
            for c in &mut f.cells {
                *c = Cell::Comb;
            }
        }
        hive.recount();
    }

    #[test]
    fn nectar_overflows_into_spare_comb_when_honey_frames_are_full() {
        let mut rng = StdRng::seed_from_u64(1);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        draw_all_comb(&mut hive);
        // Pack every honey-role frame solid with nectar, leaving spare comb only
        // on the brood/pollen frames.
        for fi in 0..hive.frames.len() {
            if is_honey_frame(fi) {
                for c in &mut hive.frames[fi].cells {
                    *c = Cell::Nectar(CELL_UNITS);
                }
            }
        }
        hive.recount();
        assert!(
            hive.honey_store_order()
                .iter()
                .all(|&fi| hive.fillable_nectar_cell(fi).is_none()),
            "the honey frames should be full for this test"
        );

        let non_honey_nectar = |h: &Hive| -> usize {
            (0..h.frames.len())
                .filter(|&fi| !is_honey_frame(fi))
                .map(|fi| h.frames[fi].count(|c| c.is_nectar()))
                .sum()
        };
        let before = non_honey_nectar(&hive);
        assert!(
            hive.store_unit(Resource::Nectar),
            "overflow should find spare comb elsewhere"
        );
        assert_eq!(
            non_honey_nectar(&hive),
            before + 1,
            "overflow nectar should land in a non-honey frame"
        );
    }

    #[test]
    fn strong_queen_spreads_brood_across_frames_with_pollen_around_it() {
        let mut rng = StdRng::seed_from_u64(7);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        draw_all_comb(&mut hive);
        // A deep pollen reserve on the outermost frames feeds the nurses while
        // she lays; it sits well outside the brood so it never confuses the
        // band-placement check below.
        for &fi in &[0usize, 7] {
            for c in &mut hive.frames[fi].cells {
                *c = Cell::Pollen(CELL_UNITS);
            }
        }
        hive.recount();

        // Lay a strong season's worth of brood, one egg at a time.
        let mut laid = 0;
        for _ in 0..500 {
            if hive.lay_egg() {
                laid += 1;
            }
        }
        assert!(laid > 300, "the queen should keep laying, not stall: {laid}");

        // The brood ball must bulge across four or more frames — including the
        // frames that flank the middle pair — instead of packing only the two
        // central frames.
        let brood_frames: Vec<usize> = (0..hive.frames.len())
            .filter(|&fi| hive.frames[fi].count(|c| c.is_brood()) > 0)
            .collect();
        assert!(
            brood_frames.len() >= 4,
            "brood should span 4+ frames, got {brood_frames:?}"
        );
        for fi in [2usize, 3, 4, 5] {
            assert!(
                hive.frames[fi].count(|c| c.is_brood()) > 0,
                "frame {fi} should hold brood, got {brood_frames:?}"
            );
        }

        // Pollen deliveries must wrap the ball: every stored pollen cell sits at
        // or beyond the brood's outer radius, never inside the laying core.
        let r = hive.brood_radius();
        hive.store(Resource::Pollen, 120);
        for fi in 0..hive.frames.len() {
            let rows = hive.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if hive.frames[fi].get(x, y).is_pollen() {
                        assert!(
                            hive.nest_dist(fi, x, y) >= r - 1.0,
                            "pollen at ({fi},{x},{y}) invaded the brood ball (r={r})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn store_unit_reports_full_only_when_no_comb_remains_anywhere() {
        let mut rng = StdRng::seed_from_u64(2);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        for f in &mut hive.frames {
            for c in &mut f.cells {
                *c = Cell::Nectar(CELL_UNITS);
            }
        }
        hive.recount();
        assert!(
            !hive.store_unit(Resource::Nectar),
            "a genuinely full hive should refuse the deposit"
        );
    }

    #[test]
    fn fresh_comb_only_grows_on_an_edge_or_against_existing_comb() {
        let mut rng = StdRng::seed_from_u64(3);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        // Start from a clean slate so only build_one's own choices populate the
        // comb (the seeded starting colony draws comb differently).
        for f in &mut hive.frames {
            for c in &mut f.cells {
                *c = Cell::Bare;
            }
        }
        hive.recount();

        // A totally bare frame must seed its first cell on an edge.
        let seed = hive
            .build_target(3)
            .expect("a bare frame should be buildable");
        let rows = hive.frames[3].rows;
        assert!(
            seed.0 == 0 || seed.1 == 0 || seed.0 == FRAME_COLS - 1 || seed.1 == rows - 1,
            "first comb {seed:?} should start on a frame edge"
        );

        // Draw a good chunk of comb, then confirm no cell ended up stranded in
        // open space: every drawn cell touches an edge or another drawn cell.
        for _ in 0..300 {
            if !hive.build_one() {
                break;
            }
        }
        for fi in 0..hive.frames.len() {
            let rows = hive.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if hive.frames[fi].get(x, y).is_bare() {
                        continue;
                    }
                    let on_edge = x == 0 || y == 0 || x == FRAME_COLS - 1 || y == rows - 1;
                    let mut touches = false;
                    for (dx, dy) in [
                        (-1i32, 0i32),
                        (1, 0),
                        (0, -1),
                        (0, 1),
                        (-1, -1),
                        (1, -1),
                        (-1, 1),
                        (1, 1),
                    ] {
                        let nx = x as i32 + dx;
                        let ny = y as i32 + dy;
                        if nx >= 0
                            && ny >= 0
                            && (nx as usize) < FRAME_COLS
                            && (ny as usize) < rows
                            && !hive.frames[fi].get(nx as usize, ny as usize).is_bare()
                        {
                            touches = true;
                            break;
                        }
                    }
                    assert!(
                        on_edge || touches,
                        "drawn cell ({x},{y}) on frame {fi} is stranded with no support"
                    );
                }
            }
        }
    }

    #[test]
    fn an_empty_top_super_shows_no_transiting_foragers() {
        use crate::sim::Clock;
        let mut rng = StdRng::seed_from_u64(11);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        assert!(hive.add_box(), "should be able to stack a super");

        // View a frame in the empty top box (frames 8..16 are bare foundation).
        hive.selected_frame = 8;
        assert!(
            hive.frames[8].cells.iter().all(|c| c.is_bare()),
            "the fresh top super must start as bare comb"
        );
        hive.reset_interior_anim();

        // A bright midday so foraging traffic would be at full tilt if it ran.
        let clock = Clock { tick: 500 };
        let mut foragers = 0;
        for _ in 0..600 {
            hive.interior_step(&clock, 1.0, &mut rng);
            foragers += hive
                .hall_bees
                .iter()
                .filter(|b| matches!(b.job, HallJob::Deliver(_) | HallJob::Leaving))
                .count();
        }
        assert_eq!(
            foragers, 0,
            "an empty top super with nothing above it should have no foragers passing through"
        );
    }

    #[test]
    fn a_congested_colony_throws_a_swarm_then_waits_out_the_cooldown() {
        let mut rng = StdRng::seed_from_u64(7);
        let mut hive = Hive::new((10, 10), 0, &mut rng);

        // Pack the comb solid (used ~= drawn, plenty of honey) and crowd the box
        // with bees, all young enough to still be alive well past the cooldown.
        for f in &mut hive.frames {
            for c in &mut f.cells {
                *c = Cell::Honey(CELL_UNITS);
            }
        }
        hive.recount();
        let template = hive.bees[0];
        // Fill-solid comb leaves the queen no room to lay (honey-bound); now
        // crowd the cavity past its per-box density threshold so the colony is
        // both congested and honey-bound. The threshold tracks MAX_POP/MAX_BOXES
        // so this stays correct if the simulation is rescaled.
        let per_box = MAX_POP as f32 / MAX_BOXES as f32;
        let crowd = (hive.boxes() as f32 * per_box * SWARM_CROWD_FRAC) as usize + 16;
        while hive.bees.len() < crowd {
            let mut b = template;
            b.born = 0;
            b.dies = 30_000;
            hive.bees.push(b);
        }
        for b in &mut hive.bees {
            b.dies = 30_000;
        }
        let before = hive.bees.len();

        // Six days in (past the 5-day cooldown, Spring) and on an economy tick.
        let clock = Clock {
            tick: 6 * TICKS_PER_DAY,
        };
        assert_eq!(clock.tick % ECON_INTERVAL, 0);
        assert!(hive.can_swarm(clock.tick, clock.season()));
        hive.economy_step(&clock, 20.0, &mut rng);

        assert_eq!(
            hive.swarms_issued, 1,
            "the congested colony should swarm once"
        );
        assert!(
            hive.bees.len() <= before / 2 + 1 && hive.bees.len() >= before / 2 - 5,
            "about half the colony should leave ({before} -> {})",
            hive.bees.len()
        );
        assert_eq!(hive.last_swarm, clock.tick);

        // Immediately afterwards the cooldown blocks a second split.
        let pop_after = hive.bees.len();
        let clock2 = Clock {
            tick: 6 * TICKS_PER_DAY + ECON_INTERVAL,
        };
        assert!(!hive.can_swarm(clock2.tick, clock2.season()));
        hive.economy_step(&clock2, 20.0, &mut rng);
        assert_eq!(
            hive.swarms_issued, 1,
            "cooldown must prevent an instant re-swarm"
        );
        assert!(
            hive.bees.len() <= pop_after,
            "no further swarm-driven loss during the cooldown"
        );
    }

    #[test]
    fn forage_split_steers_toward_whichever_store_is_short() {
        let mut rng = StdRng::seed_from_u64(31);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        let season = Season::Spring;
        hive.settings.get_mut(season).pollen_ratio = 0.4;

        // Give the colony a modest, known adult population.
        hive.bees.truncate(50);

        // 1. Both stores equally well-buffered relative to their targets: the
        //    slider is followed as-is (drive ~ 0).
        hive.counts.larvae = 30;
        hive.counts.pollen = 256;
        hive.counts.nectar = 308;
        hive.counts.honey = 307;
        let balanced = hive.effective_pollen_ratio(season);
        assert!(
            (balanced - 0.4).abs() < 0.05,
            "a balanced colony should sit near the slider ({balanced})"
        );

        // 2. Pollen-starved with hungry larvae: the split swings toward pollen.
        hive.counts.larvae = 120;
        hive.counts.pollen = 0;
        hive.counts.nectar = 500;
        hive.counts.honey = 500;
        let starved = hive.effective_pollen_ratio(season);
        assert!(
            starved > 0.7,
            "a pollen shortage with brood should recruit hard for pollen ({starved})"
        );

        // 3. Food drawdown, no brood: the split swings toward nectar.
        hive.counts.larvae = 0;
        hive.counts.pollen = 400;
        hive.counts.nectar = 0;
        hive.counts.honey = 0;
        let hungry = hive.effective_pollen_ratio(season);
        assert!(
            hungry < 0.4,
            "a food drawdown should recruit more nectar foragers ({hungry})"
        );

        // 4. Pollen in heavy surplus while food is merely comfortable: pollen
        //    collection is throttled *below* the slider even though food isn't
        //    short — this is what stops the comb filling up with beebread.
        hive.bees.truncate(50);
        while hive.bees.len() < 150 {
            let b = hive.bees[0];
            hive.bees.push(b);
        }
        hive.counts.larvae = 10;
        hive.counts.pollen = 2000;
        hive.counts.nectar = 750;
        hive.counts.honey = 750;
        let flooded = hive.effective_pollen_ratio(season);
        assert!(
            flooded < 0.25,
            "a pollen surplus should back pollen foraging well off the slider ({flooded})"
        );
    }

    #[test]
    fn advertised_patches_recruit_more_foragers() {
        use crate::sim::world::{FlowerPatch, Terrain, Tile, World};
        let mut rng = StdRng::seed_from_u64(77);
        let mut hive = Hive::new((11, 11), 0, &mut rng);

        // A bare 11x11 grass world with two nectar patches placed the *same*
        // distance either side of the forager's start, so the only thing that
        // can tilt the choice is the waggle-dance advertising.
        let nectar_patch = || FlowerPatch {
            species: crate::sim::flora::Species::WhiteClover,
            density: 1.0,
            pollen_ratio: 0.0,
            nectar: 100.0,
            max_nectar: 100.0,
            pollen: 0.0,
            max_pollen: 0.0,
            color: (240, 220, 90),
        };
        let mut tiles = Vec::with_capacity(11 * 11);
        for _ in 0..(11 * 11) {
            tiles.push(Tile {
                terrain: Terrain::Grass,
                elevation: 0.5,
                explored: true,
                flowers: None,
            });
        }
        let mut world = World { w: 11, h: 11, tiles, hive_pos: (5, 5) };
        let advertised = (1, 5);
        let plain = (9, 5);
        world.get_mut(advertised.0, advertised.1).unwrap().flowers = Some(nectar_patch());
        world.get_mut(plain.0, plain.1).unwrap().flowers = Some(nectar_patch());
        hive.known_flowers = vec![advertised, plain];

        let from = Vec2::from((5, 5));
        assert!(
            (from.dist(Vec2::from(advertised)) - from.dist(Vec2::from(plain))).abs() < 1e-3,
            "both patches must be equidistant for a fair test"
        );

        let sample = |hive: &Hive, rng: &mut StdRng| -> (u32, u32) {
            let (mut adv, mut pln) = (0u32, 0u32);
            for _ in 0..4000 {
                if let Some((tile, _)) = hive.choose_flower(from, false, 100.0, &world, rng) {
                    if tile == advertised {
                        adv += 1;
                    } else if tile == plain {
                        pln += 1;
                    }
                }
            }
            (adv, pln)
        };

        // With no advertising the two patches are picked about equally often.
        let (adv0, pln0) = sample(&hive, &mut rng);
        let ratio0 = adv0 as f32 / (pln0.max(1)) as f32;
        assert!(
            (0.8..1.25).contains(&ratio0),
            "without a dance the equidistant patches should tie ({adv0} vs {pln0})"
        );

        // Dance the near-left patch right up: it should now draw a clear crowd.
        hive.flower_ads.insert(advertised, WAGGLE_MAX);
        let (adv1, pln1) = sample(&hive, &mut rng);
        assert!(
            adv1 > pln1 * 2,
            "a fully-advertised patch should recruit far more foragers ({adv1} vs {pln1})"
        );
    }

    #[test]
    fn removing_a_box_prunes_stale_frame_references() {
        let mut rng = StdRng::seed_from_u64(9);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        assert!(hive.add_box(), "should be able to add a super");
        let top = hive.frames.len() - 1; // a frame up in the fresh top box

        // Park interior state up on the box we're about to remove: a resident
        // bee that wandered up there, a pending build spot, and the queen.
        hive.hall_bees.push(HallBee {
            frame: top,
            from: (5.0, 3.0),
            to: (6.0, 4.0),
            depart: 0,
            arrive: 100,
            job: HallJob::Resident,
        });
        hive.work_spots.push(WorkSpot {
            frame: top,
            idx: 0,
            display: Cell::Comb,
            reveal_at: 100,
        });
        hive.queen_frame = top;

        assert!(hive.remove_box(), "an empty super should remove cleanly");
        let last = hive.frames.len() - 1;
        assert!(
            hive.hall_bees.iter().all(|b| b.frame <= last),
            "no interior bee may point at the removed box"
        );
        assert!(
            hive.work_spots.iter().all(|w| w.frame <= last),
            "no work spot may point at the removed box"
        );
        assert!(hive.queen_frame <= last, "the queen must be pulled back in range");

        // Drive the interior animation, the path that used to panic on a stale
        // frame index, to prove it now runs cleanly.
        let clock = Clock::new();
        for _ in 0..80 {
            hive.interior_step(&clock, 1.0, &mut rng);
        }
    }

    #[test]
    fn better_box_insulation_saves_winter_honey() {
        use crate::sim::Clock;
        // Burn honey through a hard, sustained frost with a second super whose
        // material is the only thing that varies between runs. A better-
        // insulating super leaks less airspace heat, so the colony should have
        // to metabolise less honey to stay warm.
        let honey_burned = |mat: Material| -> u32 {
            let mut rng = StdRng::seed_from_u64(99);
            let mut hive = Hive::new((10, 10), 0, &mut rng);
            assert!(hive.add_box_of(true, mat), "should stack a second box");
            // Flood every cell with honey so adult feeding is the only sink,
            // and give the bees long lives so the population (and thus the
            // feeding rate) is identical between the two runs.
            for f in &mut hive.frames {
                for c in &mut f.cells {
                    *c = Cell::Honey(CELL_UNITS);
                }
            }
            for b in &mut hive.bees {
                b.dies = 100_000_000;
            }
            hive.recount();
            let start = hive.counts.honey;
            let mut fe = StdRng::seed_from_u64(5);
            for step in 1..=1500u64 {
                let clock = Clock { tick: step * ECON_INTERVAL };
                hive.economy_step(&clock, -5.0, &mut fe);
            }
            start - hive.counts.honey
        };

        let pine = honey_burned(Material::Pine);
        let poly = honey_burned(Material::Poly);
        assert!(
            poly < pine,
            "a well-insulated poly super should burn less winter honey than pine ({poly} vs {pine})"
        );
    }

    #[test]
    fn better_envelope_saves_winter_honey() {
        use crate::sim::Clock;
        // Same setup as the box-insulation test, but here the only thing that
        // varies is the floor + lid (the hive's thermal envelope). A poly
        // envelope holds heat in, so the cluster burns less honey to stay warm.
        let honey_burned = |floor: Material, lid: Material| -> u32 {
            let mut rng = StdRng::seed_from_u64(99);
            let mut hive = Hive::new((10, 10), 0, &mut rng);
            hive.floor = floor;
            hive.lid = lid;
            for f in &mut hive.frames {
                for c in &mut f.cells {
                    *c = Cell::Honey(CELL_UNITS);
                }
            }
            for b in &mut hive.bees {
                b.dies = 100_000_000;
            }
            hive.recount();
            let start = hive.counts.honey;
            let mut fe = StdRng::seed_from_u64(5);
            for step in 1..=1500u64 {
                let clock = Clock { tick: step * ECON_INTERVAL };
                hive.economy_step(&clock, -5.0, &mut fe);
            }
            start - hive.counts.honey
        };

        let pine = honey_burned(Material::Pine, Material::Pine);
        let poly = honey_burned(Material::Poly, Material::Poly);
        assert!(
            poly < pine,
            "a poly floor+lid should burn less winter honey than pine ({poly} vs {pine})"
        );
    }

    #[test]
    fn adding_a_box_records_its_material() {
        let mut rng = StdRng::seed_from_u64(4);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        assert_eq!(hive.box_material(0), Material::Pine, "starter box is pine");
        assert!(hive.add_box_of(true, Material::Cedar));
        assert!(hive.add_box_of(false, Material::Poly));
        assert_eq!(hive.box_material(1), Material::Cedar);
        assert_eq!(hive.box_material(2), Material::Poly);
        // Removing the top box drops its material record with it.
        assert!(hive.remove_box());
        assert_eq!(hive.boxes(), 2);
        assert_eq!(hive.box_material(1), Material::Cedar);
    }

    #[test]
    fn active_recruitment_puts_on_a_waggle_dance() {
        let mut rng = StdRng::seed_from_u64(7);
        let mut hive = Hive::new((5, 5), 0, &mut rng);
        // Strongly advertise a rich patch — the trigger for recruitment dances.
        hive.flower_ads.insert((7, 5), WAGGLE_MAX);

        // Step the interior animation through midday; a dancer should appear.
        let base = TICKS_PER_DAY / 2;
        let mut danced = false;
        for i in 0..500 {
            let c = Clock { tick: base + i };
            hive.interior_step(&c, 1.0, &mut rng);
            if hive
                .hall_bees
                .iter()
                .any(|b| matches!(b.job, HallJob::Dancing { .. }))
            {
                danced = true;
                break;
            }
        }
        assert!(
            danced,
            "a strongly-advertised patch should trigger a visible waggle dance"
        );
    }

    #[test]
    fn colony_messages_log_events_and_banner_prioritises_alerts() {
        let mut rng = StdRng::seed_from_u64(1);
        let mut hive = Hive::new((5, 5), 0, &mut rng);
        hive.log.clear();

        // Fleeting UI feedback banners but isn't kept in the history.
        hive.note(MsgLevel::Info, "picked up a frame");
        assert!(hive.log.is_empty(), "Info messages must not be logged");

        // Notices and alerts are recorded.
        hive.note(MsgLevel::Notice, "comb full");
        hive.note(MsgLevel::Alert, "starving");
        assert_eq!(hive.log.len(), 2);
        // Consecutive identical events collapse so a lasting condition logs once.
        hive.note(MsgLevel::Alert, "starving");
        assert_eq!(hive.log.len(), 2, "duplicate consecutive events collapse");

        // Within a tick (before the app drains it) a lesser message must not
        // bump a fresh alert off the banner.
        let mut hive2 = Hive::new((5, 5), 0, &mut rng);
        hive2.note(MsgLevel::Alert, "swarm issued");
        hive2.note(MsgLevel::Notice, "comb full");
        let (lvl, text) = hive2.take_banner().expect("a banner should be pending");
        assert_eq!(lvl, MsgLevel::Alert);
        assert_eq!(text, "swarm issued");
        assert!(hive2.take_banner().is_none(), "draining clears the banner");
    }

    #[test]
    fn heavy_rain_recalls_foragers_but_light_rain_lets_them_shelter() {
        use crate::sim::world::{Terrain, Tile, World};
        use crate::sim::RainKind;

        // A bare grass world — these paths never touch a flower, so no blossoms
        // are needed.
        let bare_world = || {
            let mut tiles = Vec::with_capacity(11 * 11);
            for _ in 0..(11 * 11) {
                tiles.push(Tile {
                    terrain: Terrain::Grass,
                    elevation: 0.5,
                    explored: true,
                    flowers: None,
                });
            }
            World { w: 11, h: 11, tiles, hive_pos: (5, 5) }
        };
        // Midday, so daylight-gated shelter behaviour is in effect (a bee
        // shelters through light rain by day; only at dusk would it head home).
        let clock = Clock { tick: TICKS_PER_DAY / 2 };

        // Heavy rain: a bee out gathering abandons the trip and heads home.
        let mut rng = StdRng::seed_from_u64(101);
        let mut hive = Hive::new((5, 5), 0, &mut rng);
        hive.bees.clear();
        hive.bees.push(Bee {
            pos: Vec2::from((1, 5)),
            state: BeeState::Gathering { tile: (1, 5), kind: Resource::Nectar, ticks_since: 2 },
            carry: 2.0,
            carry_kind: Resource::Nectar,
            born: 0,
            dies: 100_000,
        });
        let mut world = bare_world();
        hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::Heavy, &mut rng);
        assert!(
            matches!(
                hive.bees[0].state,
                BeeState::Traveling { purpose: Purpose::ToHive, .. }
            ),
            "heavy rain should send a gathering bee home, got {:?}",
            hive.bees[0].state
        );

        // Light rain: the same bee shelters in place — still gathering, and its
        // gather timer has not advanced.
        let mut rng = StdRng::seed_from_u64(101);
        let mut hive = Hive::new((5, 5), 0, &mut rng);
        hive.bees.clear();
        hive.bees.push(Bee {
            pos: Vec2::from((1, 5)),
            state: BeeState::Gathering { tile: (1, 5), kind: Resource::Nectar, ticks_since: 2 },
            carry: 2.0,
            carry_kind: Resource::Nectar,
            born: 0,
            dies: 100_000,
        });
        let mut world = bare_world();
        hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::Light, &mut rng);
        assert!(
            matches!(
                hive.bees[0].state,
                BeeState::Gathering { ticks_since: 2, .. }
            ),
            "light rain should leave a bee sheltering in place, got {:?}",
            hive.bees[0].state
        );
    }

    #[test]
    fn a_forager_hops_to_a_nearby_patch_when_its_blossom_runs_dry() {
        use crate::sim::world::{FlowerPatch, Terrain, Tile, World};
        let mut rng = StdRng::seed_from_u64(7);
        let mut hive = Hive::new((5, 5), 0, &mut rng);
        hive.bees.clear();

        // Two patches side by side: the one the bee is working is empty, the
        // neighbour still has nectar. Home is close enough that a hop is safe.
        let empty = (2, 5);
        let full = (3, 5);
        let mut tiles = Vec::with_capacity(11 * 11);
        for i in 0..(11 * 11) {
            let x = i % 11;
            let y = i / 11;
            let flowers = if (x, y) == empty || (x, y) == full {
                let nectar = if (x, y) == full { 5.0 } else { 0.0 };
                Some(FlowerPatch {
                    species: crate::sim::flora::Species::WhiteClover,
                    density: 1.0,
                    pollen_ratio: 0.0,
                    nectar,
                    max_nectar: 5.0,
                    pollen: 0.0,
                    max_pollen: 5.0,
                    color: (255, 200, 0),
                })
            } else {
                None
            };
            tiles.push(Tile {
                terrain: Terrain::Grass,
                elevation: 0.5,
                explored: true,
                flowers,
            });
        }
        let mut world = World { w: 11, h: 11, tiles, hive_pos: (5, 5) };
        hive.known_flowers = vec![empty, full];

        hive.bees.push(Bee {
            pos: Vec2::from(empty),
            state: BeeState::Gathering {
                tile: empty,
                kind: Resource::Nectar,
                ticks_since: GATHER_TIME - 1,
            },
            carry: 2.0,
            carry_kind: Resource::Nectar,
            born: 0,
            dies: 100_000,
        });

        let clock = Clock { tick: TICKS_PER_DAY / 2 };
        hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);

        assert!(
            matches!(
                hive.bees[0].state,
                BeeState::Traveling {
                    purpose: Purpose::ToFlower { tile: t, .. },
                    ..
                } if t == full
            ),
            "an emptied forager with room to spare should hop to the neighbouring \
             patch, got {:?}",
            hive.bees[0].state
        );
    }

    #[test]
    fn a_forager_heads_home_when_no_nearby_patch_has_forage() {
        use crate::sim::world::{FlowerPatch, Terrain, Tile, World};
        let mut rng = StdRng::seed_from_u64(7);
        let mut hive = Hive::new((5, 5), 0, &mut rng);
        hive.bees.clear();

        // The only patch the bee knows of is the empty one it is standing on:
        // nothing to hop to, so it flies home with its partial load.
        let empty = (2, 5);
        let mut tiles = Vec::with_capacity(11 * 11);
        for i in 0..(11 * 11) {
            let x = i % 11;
            let y = i / 11;
            let flowers = if (x, y) == empty {
                Some(FlowerPatch {
                    species: crate::sim::flora::Species::WhiteClover,
                    density: 1.0,
                    pollen_ratio: 0.0,
                    nectar: 0.0,
                    max_nectar: 5.0,
                    pollen: 0.0,
                    max_pollen: 5.0,
                    color: (255, 200, 0),
                })
            } else {
                None
            };
            tiles.push(Tile {
                terrain: Terrain::Grass,
                elevation: 0.5,
                explored: true,
                flowers,
            });
        }
        let mut world = World { w: 11, h: 11, tiles, hive_pos: (5, 5) };
        hive.known_flowers = vec![empty];

        hive.bees.push(Bee {
            pos: Vec2::from(empty),
            state: BeeState::Gathering {
                tile: empty,
                kind: Resource::Nectar,
                ticks_since: GATHER_TIME - 1,
            },
            carry: 2.0,
            carry_kind: Resource::Nectar,
            born: 0,
            dies: 100_000,
        });

        let clock = Clock { tick: TICKS_PER_DAY / 2 };
        hive.forage_step(&clock, &mut world, 1.0, 1.0, 1.0, RainKind::None, &mut rng);

        assert!(
            matches!(
                hive.bees[0].state,
                BeeState::Traveling { purpose: Purpose::ToHive, .. }
            ),
            "with no other patch to hop to the bee should head home, got {:?}",
            hive.bees[0].state
        );
    }

    #[test]
    fn foragers_animate_into_and_out_of_the_resource_scene() {
        let mut rng = StdRng::seed_from_u64(21);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        hive.bees.clear();
        let tile = (12, 8);
        let now = 10_000u64;

        // An arriving forager 30 ticks from landing — inside the scene window.
        hive.bees.push(Bee {
            pos: Vec2::new(0.0, 0.0),
            state: BeeState::Traveling {
                from: Vec2::new(0.0, 0.0),
                to: tile.into(),
                depart: now - 200,
                arrive: now + 30,
                purpose: Purpose::ToFlower {
                    tile,
                    kind: Resource::Nectar,
                },
            },
            carry: 0.0,
            carry_kind: Resource::Nectar,
            born: 1,
            dies: 20_000,
        });
        // A departing forager 20 ticks after lift-off from the same flower.
        hive.bees.push(Bee {
            pos: Vec2::from(tile),
            state: BeeState::Traveling {
                from: tile.into(),
                to: Vec2::new(10.5, 10.5),
                depart: now - 20,
                arrive: now + 300,
                purpose: Purpose::ToHive,
            },
            carry: 5.0,
            carry_kind: Resource::Nectar,
            born: 2,
            dies: 20_000,
        });
        // A forager bound for the tile but still far off — outside the window.
        hive.bees.push(Bee {
            pos: Vec2::new(0.0, 0.0),
            state: BeeState::Traveling {
                from: Vec2::new(0.0, 0.0),
                to: tile.into(),
                depart: now,
                arrive: now + 5_000,
                purpose: Purpose::ToFlower {
                    tile,
                    kind: Resource::Nectar,
                },
            },
            carry: 0.0,
            carry_kind: Resource::Nectar,
            born: 3,
            dies: 20_000,
        });

        let arriving = hive.bees_arriving(tile, now);
        let departing = hive.bees_departing(tile, now);
        assert_eq!(arriving.len(), 1, "only the near forager should fly in");
        assert_eq!(departing.len(), 1, "the just-left forager should fly out");
        let (s_in, _) = arriving[0];
        assert!(s_in > 0.5 && s_in <= 1.0, "arriving progress = {s_in}");
        let (s_out, _) = departing[0];
        assert!(s_out > 0.0 && s_out < 0.5, "departing progress = {s_out}");
    }

    #[test]
    fn swapping_frames_moves_comb_and_relieves_a_honey_bound_nest() {
        let mut rng = StdRng::seed_from_u64(11);
        let mut hive = Hive::new((10, 10), 0, &mut rng);

        // Fill a brood frame solid with honey (no lay room) and empty a honey
        // frame down to drawn comb (open lay room), then swap them so the empty
        // comb lands in the brood nest.
        let brood = BROOD_FRAMES[0];
        let super_f = HONEY_FRAMES[0];
        for c in &mut hive.frames[brood].cells {
            *c = Cell::Honey(CELL_UNITS);
        }
        for c in &mut hive.frames[super_f].cells {
            *c = Cell::Comb;
        }
        hive.recount();
        hive.queen_frame = brood;
        let before = hive.brood_laying_room().0;

        assert!(
            hive.swap_frames(brood, super_f),
            "a same-depth swap should report success"
        );

        // Comb contents changed slots.
        assert!(
            hive.frames[brood].cells.iter().all(|c| *c == Cell::Comb),
            "the empty comb should now sit in the brood slot"
        );
        assert!(
            hive.frames[super_f].cells.iter().all(|c| c.is_honey()),
            "the honey should have moved up to the super slot"
        );
        // The queen followed her comb to the destination slot.
        assert_eq!(hive.queen_frame, super_f);
        // The selection tracks the destination for feedback.
        assert_eq!(hive.selected_frame, super_f);
        // The brood nest now has room to lay where before it had none.
        assert!(
            hive.brood_laying_room().0 > before,
            "swapping empty comb into the brood box should open lay room ({} > {})",
            hive.brood_laying_room().0,
            before
        );
    }

    #[test]
    fn frames_of_different_depth_refuse_to_swap() {
        let mut rng = StdRng::seed_from_u64(12);
        let mut hive = Hive::new((10, 10), 0, &mut rng);
        // Add a shallow (half) box so we have frames of two depths.
        assert!(hive.add_half_box());
        let deep = BROOD_FRAMES[0];
        let shallow = hive
            .frames
            .iter()
            .position(|f| f.rows != hive.frames[deep].rows)
            .expect("the half box should add shallower frames");
        let deep_rows = hive.frames[deep].rows;
        let shallow_rows = hive.frames[shallow].rows;
        assert!(
            !hive.swap_frames(deep, shallow),
            "a cross-depth swap should be refused"
        );
        // Depths are unchanged — the swap was refused.
        assert_eq!(hive.frames[deep].rows, deep_rows);
        assert_eq!(hive.frames[shallow].rows, shallow_rows);
    }

    #[test]
    fn a_honey_bound_colony_swarms_below_the_cap_and_extra_room_prevents_it() {
        // Regression guard for the congestion model: a honey-bound colony can
        // never approach a MAX_POP-relative cap (no lay room -> few eggs), so
        // swarming must key off cavity crowding, not raw population. This colony
        // sits well under the cap yet still swarms; adding an empty box (more
        // cavity) or relieving the honey-binding must call the swarm off.
        let build = || {
            let mut rng = StdRng::seed_from_u64(3);
            let mut hive = Hive::new((10, 10), 0, &mut rng);
            for f in &mut hive.frames {
                for c in &mut f.cells {
                    *c = Cell::Honey(CELL_UNITS);
                }
            }
            hive.recount();
            let template = hive.bees[0];
            let per_box = MAX_POP as f32 / MAX_BOXES as f32;
            let crowd = (hive.boxes() as f32 * per_box * SWARM_CROWD_FRAC) as usize + 16;
            while hive.bees.len() < crowd {
                let mut b = template;
                b.born = 0;
                b.dies = 30_000;
                hive.bees.push(b);
            }
            for b in &mut hive.bees {
                b.dies = 30_000;
            }
            hive
        };

        let spring = Clock {
            tick: 6 * TICKS_PER_DAY,
        };

        // Baseline: crowded + honey-bound one-box colony swarms even though it
        // is far below the population cap.
        let hive = build();
        assert!(
            (hive.bees.len() as f32) < MAX_POP as f32 * 0.5,
            "the honey-bound colony is well under the cap ({} < {})",
            hive.bees.len(),
            MAX_POP / 2
        );
        assert!(hive.can_swarm(spring.tick, spring.season()));

        // Adding an empty box roughly doubles the cavity, so the same crowd is
        // no longer congested -> no swarm.
        let mut roomy = build();
        roomy.add_box();
        assert!(
            !roomy.can_swarm(spring.tick, spring.season()),
            "extra cavity space should relieve the congestion swarm trigger"
        );

        // Relieving the honey-binding (empty comb on the brood frames) also
        // stops the swarm, even though the box is still crowded.
        let mut unbound = build();
        for &fi in BROOD_FRAMES.iter() {
            for c in &mut unbound.frames[fi].cells {
                *c = Cell::Comb;
            }
        }
        unbound.recount();
        assert!(
            !unbound.can_swarm(spring.tick, spring.season()),
            "open lay room should keep a crowded colony from swarming"
        );
    }

    #[test]
    fn a_strong_cluster_holds_the_brood_core_warm_in_a_cold_box() {
        use crate::sim::Clock;

        // A helper that builds a hive with a fixed brood patch and a chosen
        // number of home bees, chills the box, and runs one economy tick.
        let run = |home_bees: usize| -> Hive {
            let mut rng = StdRng::seed_from_u64(99);
            let mut hive = Hive::new((10, 10), 0, &mut rng);
            // Clear the comb, then lay a solid patch of 200 eggs on the brood
            // frames so the cluster has a definite core to protect.
            for f in &mut hive.frames {
                for c in &mut f.cells {
                    *c = Cell::Bare;
                }
            }
            let mut laid = 0;
            'lay: for &fi in BROOD_FRAMES.iter() {
                let rows = hive.frames[fi].rows;
                for y in 0..rows {
                    for x in 0..FRAME_COLS {
                        if laid >= 200 {
                            break 'lay;
                        }
                        hive.frames[fi].set(x, y, Cell::Egg { age: 0 });
                        laid += 1;
                    }
                }
            }
            hive.recount();
            // Populate the colony with exactly `home_bees` resting house bees.
            let template = hive.bees[0];
            hive.bees.clear();
            for _ in 0..home_bees {
                let mut b = template;
                b.born = 0;
                b.dies = 40_000;
                b.state = BeeState::InHive { until: 0 };
                hive.bees.push(b);
            }
            // Start the box already cold and hit it with a hard frost so the box
            // air cannot be kept warm this tick. Two economy steps span the same
            // game-time (and so the same chilling dose) regardless of tick scale.
            hive.hive_temp = 22.0;
            let clock = Clock { tick: 100 };
            hive.economy_step(&clock, -5.0, &mut rng);
            hive.economy_step(&clock, -5.0, &mut rng);
            hive
        };

        // A big colony packs the brood and holds the core in the safe band even
        // though the surrounding box air stays cold.
        let strong = run(160);
        assert!(
            strong.hive_temp < BROOD_MIN,
            "the box air should still be cold ({:.1})",
            strong.hive_temp
        );
        assert!(
            strong.brood_temp >= BROOD_MIN,
            "a strong cluster should hold the brood core warm (brood {:.1}, box {:.1})",
            strong.brood_temp,
            strong.hive_temp
        );
        assert_eq!(
            strong.counts.eggs, 200,
            "no brood should be lost while the cluster protects it"
        );

        // A depleted colony cannot cover the same brood: the core chills and
        // brood is lost.
        let weak = run(4);
        assert!(
            weak.brood_temp < BROOD_MIN,
            "a thin cluster cannot keep the core warm (brood {:.1})",
            weak.brood_temp
        );
        assert!(
            weak.counts.eggs < 200,
            "chilled brood should be lost when the cluster is too small"
        );
        assert!(
            strong.brood_temp > weak.brood_temp,
            "more home bees must mean a warmer brood core ({:.1} vs {:.1})",
            strong.brood_temp,
            weak.brood_temp
        );
    }

    #[test]
    fn winter_cluster_eats_honey_from_the_centre_outward() {
        let mut rng = StdRng::seed_from_u64(5);
        let mut hive = Hive::new((0, 0), 0, &mut rng);
        // Clear the hive, then pack one brood frame solid with honey so the
        // only stores sit on the frame the winter cluster is centred on.
        for f in &mut hive.frames {
            for c in &mut f.cells {
                *c = Cell::Bare;
            }
        }
        let fi = BROOD_FRAMES[0];
        hive.queen_frame = fi;
        let rows = hive.frames[fi].rows;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                hive.frames[fi].set(x, y, Cell::Honey(CELL_UNITS));
            }
        }
        hive.recount();

        // Eat a quarter of the frame from the centre outward.
        let (cx, cy) = hive.frame_center(fi);
        let eat = (FRAME_COLS * rows) / 4;
        for _ in 0..eat {
            assert!(hive.take_food_centre(), "there is honey left to eat");
        }

        // Every hollowed-out (now bare comb) cell must sit at least as close to
        // the frame centre as every honey cell still in store.
        let mut max_eaten = 0.0f32;
        let mut min_left = f32::MAX;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                let dx = x as f32 - cx;
                let dy = (y as f32 - cy) * 2.0;
                let d = dx * dx + dy * dy;
                match hive.frames[fi].get(x, y) {
                    Cell::Comb => max_eaten = max_eaten.max(d),
                    Cell::Honey(_) => min_left = min_left.min(d),
                    _ => {}
                }
            }
        }
        assert!(
            max_eaten <= min_left,
            "winter feeding should hollow the nest centre first ({max_eaten} vs {min_left})"
        );
    }

    #[test]
    fn nurse_bees_starve_larvae_when_the_pollen_runs_out() {
        use crate::sim::{Clock, Season};

        // Build a colony with a block of open larvae and plenty of honey, then
        // run it warm (no chill loss) with laying and building frozen so the
        // only thing that can change the larva count is nurse feeding.
        let setup = |with_pollen: bool| -> (u32, u32) {
            let mut rng = StdRng::seed_from_u64(9);
            let mut hive = Hive::new((0, 0), 0, &mut rng);
            for f in &mut hive.frames {
                for c in &mut f.cells {
                    *c = Cell::Bare;
                }
            }
            let bf = BROOD_FRAMES[0];
            let rows = hive.frames[bf].rows;
            let mut laid = 0;
            'lay: for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if laid >= 100 {
                        break 'lay;
                    }
                    hive.frames[bf].set(x, y, Cell::Larva { age: 0 });
                    laid += 1;
                }
            }
            // Ample honey on a flank frame so honey never limits.
            let hf = HONEY_FRAMES[0];
            let hrows = hive.frames[hf].rows;
            for y in 0..hrows {
                for x in 0..FRAME_COLS {
                    hive.frames[hf].set(x, y, Cell::Honey(CELL_UNITS));
                }
            }
            if with_pollen {
                let pf = POLLEN_FRAMES[0];
                let prows = hive.frames[pf].rows;
                for y in 0..prows {
                    for x in 0..FRAME_COLS {
                        hive.frames[pf].set(x, y, Cell::Pollen(CELL_UNITS));
                    }
                }
            }
            hive.recount();
            for s in [Season::Spring, Season::Summer, Season::Autumn, Season::Winter] {
                let cfg = hive.settings.get_mut(s);
                cfg.egg_rate = 0.0;
                cfg.target_empty = 0.0;
            }
            let before = hive.counts.larvae;
            // Under 1600 ticks so no larva matures to capped and confounds the
            // count; long enough for the pollen debt to bite.
            let mut clock = Clock::new();
            for _ in 0..1000 {
                clock.tick += 1;
                hive.economy_step(&clock, 20.0, &mut rng);
            }
            (before, hive.counts.larvae)
        };

        let (before_dry, after_dry) = setup(false);
        assert!(
            after_dry < before_dry,
            "without pollen the nurses should lose larvae ({before_dry} -> {after_dry})"
        );

        let (before_fed, after_fed) = setup(true);
        assert_eq!(
            before_fed, after_fed,
            "with pollen on hand every larva should survive ({before_fed} -> {after_fed})"
        );
    }
}
