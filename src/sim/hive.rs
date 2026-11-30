use rand::{Rng, RngExt};
use serde::{Deserialize, Serialize};

use crate::geometry::Vec2;
use crate::pollen;

use super::drones::DronePool;
use super::interior::*;
use super::observation::{Observation, Snapshot};
use super::queen::{Queen, QueenGrade};
use super::scale::{
    AGENTS_PER_BROOD_CELL, REAL_BEES_PER_AGENT, REAL_CELLS_PER_SIM_CELL, REAL_DAYS_PER_GAME_DAY,
    comb_cells, real_days, store_units, ticks_to_real_days,
};
use super::stats::{DayCounters, DeathCause};
use super::time::{Clock, REF_LAT, Season, TICKS_PER_DAY, day_length_hours};

mod economy;
mod forage;
mod instruments;
// Crate-visible so the geometry diagnostic can read its search counters and
// so the types its public methods hand back can be named.
pub(crate) mod interior_anim;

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
    /// What this bee has seen and not yet told the colony.
    ///
    /// A forager's news reaches the hive when *she* does — she dances it on the
    /// comb, she does not radio it in. Until then the colony keeps acting on its
    /// older picture, so several bees can be dispatched to a patch the first one
    /// has already found stripped. That lag is the point: it is what the waggle
    /// dance is for, and it is why a colony over-commits to a finished flow.
    #[serde(default)]
    pub news: Option<Sighting>,
    /// True if this bee was reared as a *diutinus* (winter) bee: a long-lived
    /// autumn bee with the fat body and vitellogenin stores to carry the
    /// colony through to spring (Fluri 1982; Amdam & Omholt 2002).
    ///
    /// Caste is decided once, at emergence, from what the colony was doing at
    /// the time — not from the date. Old saves predate the distinction and
    /// default to summer bees; [`Hive::migrate_life_cycle`] sets it from the
    /// lifespan they were given.
    #[serde(default)]
    pub winter: bool,
}

/// One thing a bee saw with her own eyes: a site, and what was on it at the
/// time. Carried home and folded into [`Hive::known_flowers`].
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Sighting {
    pub tile: (i32, i32),
    pub nectar: f32,
    pub pollen: f32,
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
    /// entrance to recruit nestmates. She dances the patch at `tile` until
    /// `until`; see [`Hive::dance`] for how that becomes a figure-eight.
    Dancing { until: u64, tile: (i32, i32) },
}

/// A waggle dance: the figure-eight by which a forager tells the colony where
/// she has been.
///
/// The dance is the one piece of bee behaviour everybody has heard of, and it
/// is worth getting right. On the vertical face of the comb, in the dark, a
/// dancer takes **straight up as the direction of the sun** and runs off at the
/// angle the flowers lie at relative to it, waggling her abdomen as she goes.
/// The *length* of that run carries the distance — roughly a second of waggling
/// per kilometre of flight. She then loops back to the start, alternating left
/// and right, and runs it again.
///
/// So the same patch is danced at a different angle every hour as the sun moves
/// round, and a near patch collapses into a tight round dance with barely any
/// run at all. Both of those fall out of the maths below rather than being
/// special-cased.
#[derive(Clone, Copy, Debug)]
pub struct Dance {
    /// Direction of the waggle run on the comb, radians clockwise from
    /// straight up.
    pub angle: f32,
    /// How long one waggle run lasts, in ticks. Stands for the distance out.
    pub run: f32,
}

/// Ticks of waggle run per tile of flight. A hex is about 170 m, and a real
/// dancer waggles for roughly a second per kilometre; at five ticks to the
/// second that is about 0.85 ticks per tile.
const WAGGLE_TICKS_PER_TILE: f32 = 0.85;
/// Ticks spent looping back round to the start of the run. The return loop is
/// fairly constant in a real dance however far the run itself is.
const WAGGLE_RETURN: f32 = 7.0;
/// How far across the comb a full waggle run carries her, in cell widths per
/// tick of run, and the shortest and longest run she will ever actually walk.
///
/// The clamp is the whole point. Distance to the flowers is told by how *long*
/// she waggles, not by how far she walks — a real dancer's run is about a
/// centimetre and a half of comb whether the food is over the fence or five
/// kilometres off. Scaling the length by the duration as well encoded the
/// distance twice over, and a dancer advertising a far patch paced several
/// cells up the frame and turned round, over and over, which is not a dance.
const WAGGLE_REACH: f32 = 0.13;
const WAGGLE_RUN: (f32, f32) = (0.6, 2.2);
/// Side-to-side waggle of the abdomen during the run, in cell widths, and how
/// fast she shakes it.
const WAGGLE_SHAKE: f32 = 0.12;
const WAGGLE_SHAKE_RATE: f32 = 4.0;

/// How tall a drawn comb row is against how wide a column is. `Dance::offset`
/// is isotropic in cell widths, so a view has to stretch its `y` by this — and
/// the sim has to allow for the stretch when it reserves room for a dance.
/// The graphical view's own figure is checked against this one by a test.
pub const COMB_ROW_ASPECT: f32 = 1.154_700_5;

impl Dance {
    /// Work out the dance a bee would perform at `hive` for flowers at `tile`,
    /// with the sun standing at `sun` radians clockwise from north.
    pub fn new(hive: (i32, i32), tile: (i32, i32), sun: f32) -> Self {
        let from: Vec2 = hive.into();
        let to: Vec2 = tile.into();
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        // North is -y on the world grid, so this is a compass bearing.
        let bearing = dx.atan2(-dy);
        let dist = (dx * dx + dy * dy).sqrt();
        Self {
            angle: bearing - sun,
            run: dist * WAGGLE_TICKS_PER_TILE,
        }
    }

    /// How far up the comb one waggle run actually carries her, in cell widths.
    fn reach(&self) -> f32 {
        (self.run * WAGGLE_REACH).clamp(WAGGLE_RUN.0, WAGGLE_RUN.1)
    }

    /// Where the dancer stands, relative to the cell she is dancing over, `t`
    /// ticks into the dance. Returned in cell widths on an *isotropic* pair of
    /// axes (x right, y down), so each view scales `y` by its own row height.
    pub fn offset(&self, t: f32) -> (f32, f32) {
        let cycle = self.run + WAGGLE_RETURN;
        let circuit = (t / cycle).floor();
        let phase = t - circuit * cycle;
        // Alternate which side she loops back on, so the two halves of the
        // figure-eight are traced in turn.
        let side = if circuit as i64 % 2 == 0 { 1.0 } else { -1.0 };
        // On the comb, straight up is the sun, and the run heads off at
        // `angle` clockwise from it. `perp` is her right hand as she runs.
        let run_dir = (self.angle.sin(), -self.angle.cos());
        let perp = (self.angle.cos(), self.angle.sin());
        // Along the run, and across it.
        let (along, across) = if phase < self.run {
            let u = phase / self.run.max(1e-3);
            (u, (u * WAGGLE_SHAKE_RATE * self.run).sin() * WAGGLE_SHAKE)
        } else {
            // The return loop: a half circle back from the far end of the run
            // to its start, bulging out to one side.
            let u = (phase - self.run) / WAGGLE_RETURN;
            let a = u * std::f32::consts::PI;
            (
                0.5 + a.cos() * 0.5,
                side * a.sin() * (self.reach() * 0.55 + 0.5),
            )
        };
        let d = along * self.reach();
        (
            run_dir.0 * d + perp.0 * across,
            run_dir.1 * d + perp.1 * across,
        )
    }

    /// How far from her dance-floor cell the figure-eight ever carries her, in
    /// cell widths. The run reaches `reach()`; the return loop bulges out to
    /// the side as it goes, so the far corner of the loop is the extreme.
    pub fn extent(&self) -> f32 {
        let r = self.reach();
        r.hypot(r * 0.55 + 0.5).max(r + WAGGLE_SHAKE)
    }

    /// The widest any dance can be, whatever is being advertised. The sim
    /// reserves this much room round a dance floor, because the sun swings a
    /// dancer's run round through the dance and the distance she is
    /// advertising is not known when her spot is picked.
    pub fn max_extent() -> f32 {
        Self {
            angle: 0.0,
            run: f32::MAX,
        }
        .extent()
    }

    /// Which way the dancer is pointing `t` ticks in, in radians clockwise from
    /// straight up the comb. She holds the run's heading while waggling, then
    /// turns right round through the return loop to line up for the next run.
    pub fn facing(&self, t: f32) -> f32 {
        let cycle = self.run + WAGGLE_RETURN;
        let circuit = (t / cycle).floor();
        let phase = t - circuit * cycle;
        if phase < self.run {
            return self.angle;
        }
        let side = if circuit as i64 % 2 == 0 { 1.0 } else { -1.0 };
        let u = (phase - self.run) / WAGGLE_RETURN;
        self.angle + side * u * std::f32::consts::TAU
    }
}

/// What a house bee is busy with when she is not walking somewhere.
///
/// A hive full of bees all crossing the comb at one speed reads as a shimmer
/// rather than as a crowd — real house bees are mostly *standing still*, doing
/// one of a handful of jobs, and only the odd one is in transit at any moment.
/// The chore a bee takes up is decided by what she finds under her feet when
/// she stops, and it sets how long she stays, how far she steps next, and (in
/// the graphical view) whether her wings are folded or beating.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chore {
    /// Milling about the comb with nowhere particular to be.
    Mill,
    /// Standing over brood, feeding larvae — a nurse spends most of her life
    /// head-down in cells, barely moving between them.
    Nurse,
    /// Polishing an empty cell ready for the queen to lay in.
    Clean,
    /// Parked with her wings beating, driving air through the nest.
    Fan,
    /// Hanging still at the working edge of the comb, secreting wax.
    Festoon,
    /// Watching a waggle dance: stood close behind the dancer with her
    /// antennae on her, reading off the bearing and the distance. A dance with
    /// nobody attending it is a bee talking to an empty room — the audience is
    /// most of what makes the dance read as the message it is.
    Watch,
    /// In the queen's court: standing close about her, facing inwards, grooming
    /// and feeding her. A bee only holds this chore while the queen is on her
    /// frame, and she gives it up to go back to ordinary work rather than
    /// vanishing, so the court is always drawn from the crowd around it.
    Attend,
}

impl Chore {
    /// Ticks she stands on the spot once she gets there, before moving on.
    fn dwell(self) -> (u64, u64) {
        match self {
            Chore::Mill => (10, 60),
            Chore::Nurse => (45, 150),
            Chore::Clean => (25, 80),
            Chore::Fan => (90, 260),
            Chore::Festoon => (120, 320),
            // An attendant re-reads her place often, because the queen she is
            // keeping station on is herself walking.
            Chore::Attend => (4, 14),
            // A follower holds still and pays attention.
            Chore::Watch => (20, 70),
        }
    }

    /// How far (in comb columns) her next step carries her.
    fn step(self) -> (f32, f32) {
        match self {
            Chore::Mill => (1.5, 6.0),
            Chore::Nurse => (0.6, 2.2),
            Chore::Clean => (0.8, 3.0),
            Chore::Fan => (0.3, 1.0),
            Chore::Festoon => (0.4, 1.5),
            Chore::Attend => (0.2, 1.2),
            Chore::Watch => (0.3, 1.2),
        }
    }

    /// Whether she beats her wings where she stands — only the fanners do.
    pub fn fanning(self) -> bool {
        matches!(self, Chore::Fan)
    }
}

/// A bee animated inside the hive view. Each is bound to a single frame face and
/// walks one straight leg between two cells, then stands there for a spell; its
/// on-screen position is derived lazily from the leg's endpoints and the elapsed
/// ticks, so animating them is cheap no matter how many boxes are stacked. A `y`
/// at or beyond the frame's row count means the bee is down in the entrance
/// approach below the comb.
#[derive(Clone, Copy, Debug)]
pub struct HallBee {
    pub frame: usize,
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub depart: u64,
    /// Tick she finishes walking and stops on `to`.
    pub arrive: u64,
    /// Tick she is free to set off again. She walks until `arrive` and then
    /// stands on `to` until here, which is what stops the whole crowd gliding
    /// about without pause.
    pub until: u64,
    pub job: HallJob,
    /// What she is doing while she stands (meaningful for residents).
    pub chore: Chore,
    /// Heading of her current leg, in frame space (radians, 0 = +x). Kept when
    /// she is standing still so she doesn't snap round to face east, and
    /// carried from leg to leg so she meanders in arcs instead of zig-zagging.
    pub heading: f32,
    /// Her own walking pace, as a multiple of [`INTERIOR_SPEED`]. Every bee
    /// used to walk at exactly the same speed, which is the other half of why
    /// the crowd moved as one.
    pub pace: f32,
    /// A load she is visibly carrying in from the field, if any. A bee painted
    /// with full pollen baskets who walks to a cell and leaves it as empty as
    /// she found it is a plain contradiction, so only a bee who is actually
    /// filling a cell wears one.
    pub load: Option<Resource>,
}

impl HallBee {
    /// A bee setting off from `from` to `to` on `frame` at `depart`, walking at
    /// her normal pace with no pause at the far end.
    pub fn new(frame: usize, from: (f32, f32), to: (f32, f32), depart: u64, job: HallJob) -> Self {
        let arrive = depart + leg_ticks(from, to, 1.0);
        Self {
            frame,
            from,
            to,
            depart,
            arrive,
            until: arrive,
            job,
            chore: Chore::Mill,
            heading: heading_of(from, to, 0.0),
            pace: 1.0,
            load: None,
        }
    }

    /// The same bee, visibly carrying `load` in from the field.
    pub fn carrying(mut self, load: Option<Resource>) -> Self {
        self.load = load;
        self
    }

    /// The same bee, standing on the far end of her leg until `until`.
    pub fn holding(mut self, until: u64) -> Self {
        self.until = until.max(self.arrive);
        self
    }

    /// The same bee, with chore `chore`.
    pub fn doing(mut self, chore: Chore) -> Self {
        self.chore = chore;
        self
    }

    /// Set her walking from where she now stands to `to`, at her own pace, and
    /// standing there `dwell` ticks once she arrives.
    pub fn walk_to(&mut self, to: (f32, f32), tick: u64, dwell: u64) {
        self.heading = heading_of(self.to, to, self.heading);
        self.from = self.to;
        self.to = to;
        self.depart = tick;
        self.arrive = tick + leg_ticks(self.from, to, self.pace);
        self.until = self.arrive + dwell;
    }

    /// Interpolated frame-space position at fractional time `time` (whole tick
    /// plus renderer sub-tick), easing in and out of the leg so she starts and
    /// stops like a walking insect rather than at a constant glide, and holding
    /// on the far end through her dwell.
    ///
    /// `time` counts ticks from the start of the game, which is why it is
    /// `f64`. At 2,000 ticks a game-day a three-year-old save is already past
    /// 288,000, where an `f32` can only resolve about 1/32 of a tick and a
    /// ten-year-old one 1/16; the sub-tick the renderer hands in is finer than
    /// that, so in `f32` the whole crowd advances in visible steps.
    pub fn pos(&self, time: f64) -> (f32, f32) {
        let span = self.arrive.saturating_sub(self.depart).max(1) as f64;
        let t = ((time - self.depart as f64) / span).clamp(0.0, 1.0) as f32;
        let e = t * t * (3.0 - 2.0 * t);
        (
            self.from.0 + (self.to.0 - self.from.0) * e,
            self.from.1 + (self.to.1 - self.from.1) * e,
        )
    }

    /// Whether she has both arrived and finished standing there.
    fn arrived(&self, tick: u64) -> bool {
        tick >= self.until
    }
}

/// The frame-space heading from `from` to `to`, or `fallback` when the two are
/// the same point (a bee loitering on a cell keeps facing the way she came).
fn heading_of(from: (f32, f32), to: (f32, f32), fallback: f32) -> f32 {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    if dx.abs() < 1e-4 && dy.abs() < 1e-4 {
        fallback
    } else {
        // Plain frame-cell space: a column and a row count the same. Each view
        // owns the aspect its own comb is drawn at (the honeycomb's rows are
        // 1.5 hex-sizes to a column's √3, a terminal's are a character tall to
        // a column's two wide), and converts on the way to the screen. Baking
        // one view's aspect in here is what had bees walking off at one angle
        // while pointing at another.
        dy.atan2(dx)
    }
}

/// Interior walking speed, in cell-widths per tick, used to pace a bee's leg.
///
/// A drawn bee is roughly a comb cell long, so this is very nearly her own
/// length per second — which is about what a bee crossing a frame actually
/// does. It used to be three times that: no gait can keep up with a body
/// covering four of its own lengths a second, so however her legs were
/// animated she read as sliding over the comb rather than walking on it.
const INTERIOR_SPEED: f32 = 0.2;
/// Range of per-bee pace multipliers on [`INTERIOR_SPEED`], so no two house
/// bees cross the comb at quite the same speed.
const INTERIOR_PACE: (f32, f32) = (0.55, 1.6);
/// How many residents may join or leave the hall in one tick once it is
/// stocked.
///
/// The hall is sized from how many of the colony's bees are *not* out in the
/// field, and that number does not drift — it moves in cohorts. Measured over
/// a day, a single tick could add thirty bees to the comb and another could
/// take two hundred and thirty-four off it, which is what made clumps of bees
/// blink in and out of the frame. The limit turns a cohort into a stream.
const RESIDENT_CHURN_PER_TICK: usize = 24;
/// How far past the comb's edge, in cells, a resident joining the hall on the
/// frame being watched starts her walk on.
///
/// Far enough out to be past the renderer's edge fade, so she walks onto the
/// comb out of nothing rather than appearing on it — which is also the truth
/// of it, since the frame has a second face and the bees go round the bars
/// between them all day.
const RESIDENT_EDGE_ON: f32 = 0.6;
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

/// One stretch of the queen's planned walk: she crosses frame face `frame` from
/// `from` to `to` between `depart` and `arrive`, then stays on `to` until
/// `until` (inspecting or laying in the cell, or out of sight while crossing to
/// another frame face).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueenLeg {
    pub frame: usize,
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub depart: u64,
    pub arrive: u64,
    pub until: u64,
}

impl QueenLeg {
    /// Frame-space position at fractional time `time`, easing in and out of
    /// each leg so she starts and stops like a walking insect rather than at a
    /// constant glide.
    pub fn pos(&self, time: f64) -> (f32, f32) {
        let span = self.arrive.saturating_sub(self.depart).max(1) as f64;
        let t = ((time - self.depart as f64) / span).clamp(0.0, 1.0) as f32;
        let e = t * t * (3.0 - 2.0 * t);
        (
            self.from.0 + (self.to.0 - self.from.0) * e,
            self.from.1 + (self.to.1 - self.from.1) * e,
        )
    }
}

/// The queen's smoothly-animated walk over the comb, planned ahead as a queue of
/// legs. She strolls the brood nest, walks onto each cell she lays in (so the
/// egg appears under her), and reaches another frame face by walking off the
/// edge of this one and back in on the other — never jumping. Interior-view
/// only; rebuilt while the hive is open and never persisted.
#[derive(Clone, Debug, Default)]
pub struct QueenAnim {
    /// Planned legs, oldest first; contiguous in time. Legs that have fully
    /// played out are pruned, but the last one is always kept as her resting
    /// place.
    pub legs: std::collections::VecDeque<QueenLeg>,
    /// False until she has been placed at least once, so entering a hive snaps
    /// her onto her logical cell rather than sliding in from a stale position.
    pub ready: bool,
    /// Heading (radians, frame-space) of her idle stroll, kept between legs so
    /// she meanders in gentle arcs rather than jittering back and forth.
    pub heading: f32,
}

impl QueenAnim {
    /// The leg she is on at fractional time `time`.
    pub fn leg_at(&self, time: f64) -> Option<&QueenLeg> {
        if !self.ready {
            return None;
        }
        self.legs
            .iter()
            .find(|l| time < l.until as f64)
            .or(self.legs.back())
    }

    /// Which frame face she is on, and where, at fractional time `time` (whole
    /// tick plus renderer sub-tick).
    pub fn at(&self, time: f64) -> Option<(usize, (f32, f32))> {
        self.leg_at(time).map(|l| (l.frame, l.pos(time)))
    }

    /// The final leg of her current plan (where she will end up).
    pub fn end(&self) -> Option<&QueenLeg> {
        self.legs.back()
    }

    /// The tick she finishes everything planned and is free to stroll again.
    pub fn free_at(&self) -> u64 {
        self.legs.back().map_or(0, |l| l.until)
    }
}

/// Ticks the queen dwells on a cell after arriving before her egg is revealed
/// there, so she is visibly settled over it as it appears.
const QUEEN_LAY_LOITER: u64 = 4;
/// Her dwell per egg once she is running behind a burst of laying.
const QUEEN_LAY_LOITER_BUSY: u64 = 2;
/// Fastest she hurries (as a multiple of `QUEEN_SPEED`) when the lay outruns
/// her; past this, eggs wait for her rather than her breaking into a sprint.
///
/// S2 roughly doubled her rate — a real queen's 1,500–2,000 eggs a day, rather
/// than the slider's — so her round has to carry twice the traffic if the comb
/// is not to fill with eggs she was never seen to lay.
const QUEEN_MAX_PACE: f32 = 2.5;

/// Ticks for a bee to walk a leg between two frame-space points at `pace` times
/// her normal speed. Cells are about twice as tall as wide, so the vertical
/// axis is scaled to match the display.
fn leg_ticks(from: (f32, f32), to: (f32, f32), pace: f32) -> u64 {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let d = (dx * dx + dy * dy).sqrt();
    (d / (INTERIOR_SPEED * pace.max(0.1))).max(5.0) as u64
}

/// The queen's walking pace, in cell-widths per tick. She is a much bigger
/// animal than her daughters and she is not strolling — she is working a
/// laying round, and the eggs she has already laid are waiting on her to reach
/// their cells. Her tempo is set by that round rather than by a worker's walk.
const QUEEN_SPEED: f32 = 0.45;
/// How far past the comb's edge (in cells) she walks when rounding a frame's
/// side or bottom bar on her way to another face, so she is out of view before
/// the switch.
const QUEEN_EDGE_OFF: f32 = 1.0;
/// How much room (in comb columns) the crowd leaves around the queen, so she
/// and her court are not walked over by every passing house bee.
const QUEEN_SPACE: f32 = 1.6;
/// Ticks spent out of sight squeezing round the bar between two adjacent
/// frame faces (per frame crossed).
const QUEEN_CROSS_TICKS: u64 = 5;
/// If her planned walk already runs this many ticks into the future, fresh eggs
/// stop queueing their own visit and are revealed as she finishes the round,
/// so a burst of laying can never leave her endlessly behind.
const QUEEN_MAX_BACKLOG: u64 = 600;

/// Ticks for the queen to walk between two frame-space points at `pace` times
/// her normal speed (rows count double, as in `leg_ticks`). A zero-length leg
/// takes no time.
fn queen_leg_ticks(from: (f32, f32), to: (f32, f32), pace: f32) -> u64 {
    let dx = to.0 - from.0;
    let dy = (to.1 - from.1) * 2.0;
    let d = (dx * dx + dy * dy).sqrt();
    if d < 0.01 {
        0
    } else {
        (d / (QUEEN_SPEED * pace)).ceil().max(2.0) as u64
    }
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

/// One forager's pollen load as the views see it: her seed, how full her
/// baskets are (0 .. 1 of a full load) and the tile she packed them on, where
/// that is known. See [`Hive::pollen_loads`].
pub type PollenLoad = (u64, f32, Option<(i32, i32)>);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hive {
    /// Stable identity for queued work; unlike its yard index or queen, this
    /// stays with the colony through a move or requeening.
    #[serde(default)]
    pub work_id: u64,
    #[serde(default)]
    split_sequence: u64,
    #[serde(default)]
    forage_storage_blocked: bool,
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
    /// The flower the last load of pollen packed into the comb came off.
    ///
    /// A colony works one or two flows at a time rather than everything in the
    /// landscape at once, so this is a fair answer to "what colour are the
    /// loads coming in the door today" — which is what the hive views draw on
    /// the baskets of the bees carrying pollen up from the entrance, there
    /// being no other record of what any one of them is carrying.
    ///
    /// Not saved: it is a scrap of presentation, and a loaded colony simply
    /// starts with no opinion until the next load goes in.
    #[serde(skip)]
    pub last_pollen: Option<pollen::Source>,
    pub bees: Vec<Bee>,
    pub settings: SeasonalSettings,
    /// What the colony *remembers* about the forage sites it knows.
    ///
    /// Foragers choose between these records, not between the tiles' live
    /// contents. A patch remembered as rich stays attractive until a bee goes
    /// and finds otherwise; one remembered as bare is left alone however much
    /// it has since regrown, until a scout happens past and takes another look.
    ///
    /// That gap between the colony's map and the real landscape is what gives
    /// scouting a permanent job. The ground keeps changing underneath the
    /// colony — patches regrow within the day, and the seasonal reseat swaps
    /// the flora outright every month — and the only way that news reaches the
    /// hive is a bee flying out and seeing it. Reading the world directly
    /// instead made every colony omniscient, and left scouts with nothing to
    /// discover the moment the map was uncovered.
    ///
    /// Rebuilt continuously from foraging, so it is never persisted.
    #[serde(skip)]
    pub known_flowers: Vec<FlowerMemory>,
    /// Waggle-dance recruitment: transient per-patch "advertising" that builds
    /// up when a forager returns with a full load and decays over time. It
    /// nudges other foragers toward recently-productive patches in
    /// `choose_flower`, so a rich find visibly draws a growing crowd — the
    /// colony's real recruitment behaviour. Rebuilt continuously from foraging,
    /// so it is never persisted.
    #[serde(skip)]
    flower_ads: ahash::AHashMap<(i32, i32), f32>,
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
    /// The queen's smoothly-animated position over the comb. Interior-view only.
    #[serde(skip)]
    pub queen_anim: QueenAnim,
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
    /// The last tick the foragers were stepped to, so a fast-tier hive's next
    /// span covers exactly the ticks since (see [`Hive::forage_gap`]).
    #[serde(skip)]
    pub(crate) foraged_to: u64,
    /// How much of the ground around the hive is already all seen, so that
    /// flights over it can skip lifting fog that isn't there.
    #[serde(skip)]
    pub(crate) seen_around: SeenAround,
    /// Number of water carriers currently loitering at the hive with water
    /// ready for cooling (recomputed each forage step).
    pub water: u32,
    /// Nearest water tile to the hive (cached; water crew fly here).
    pub water_source: Option<(i32, i32)>,
    /// The overnight move this hive is booked onto, by
    /// [`crate::sim::migration::Move::id`], while it waits for dusk.
    #[serde(default)]
    pub bound_for: Option<u32>,
    /// Until this tick the colony is relearning where home is after a move,
    /// and forages at [`crate::sim::migration::REORIENT_FACTOR`].
    #[serde(default)]
    pub reorient_until: u64,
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
    /// The colony's queen and her hidden traits (see [`crate::sim::queen`]).
    /// While the colony is queenless this is the queen it is rearing, who
    /// starts laying when `queenless_until` runs out. Saves from before queens
    /// existed load with an average stock queen.
    #[serde(default)]
    pub queen: Queen,
    /// How many swarms this colony has thrown (shown in the panel).
    #[serde(default)]
    pub swarms_issued: u32,
    /// A swarm that has just left, as `(bees, queen)`, waiting for the App to
    /// hang it in a tree near the yard (ROADMAP §12). Taken the same tick.
    #[serde(skip)]
    pub swarm_out: Option<(usize, Queen)>,
    /// The drones a queen reared here would mate with, refreshed daily from
    /// the colonies around (`sim::drones`).
    #[serde(default)]
    pub drones: DronePool,
    /// What the player *knows* about this colony: the last hands-on reading and
    /// any instruments fitted. Deliberately separate from the state above, which
    /// is the truth and is never shown to the player directly outside the
    /// interior view. See [`crate::sim::observation`].
    #[serde(default)]
    pub obs: Observation,
    /// Whether, at the last economy step, the queen was being held back for
    /// want of pollen — what an inspection sees as thin beebread round the
    /// brood. Runtime only; the next step after a load sets it again.
    #[serde(skip)]
    pollen_short: bool,
    lay_debt: f32,
    /// Pollen units stored in the comb lately, decaying with a time constant of
    /// [`POLLEN_FRESH_DAYS`] real days.
    ///
    /// Standing bee bread says what the colony has saved; this says what is
    /// coming in the door, which is the signal a brood nest actually grows on.
    /// A Tasmanian colony restarting brood in July is not doing it on its
    /// winter stores — it is doing it on wattle pollen arriving that week.
    /// Defaulted so saves written before it existed simply start with no
    /// remembered flow.
    #[serde(default)]
    pollen_fresh: f32,
    /// Fractional agents owed by emerged brood, carried between economy steps.
    ///
    /// One sim cell of brood is [`AGENTS_PER_BROOD_CELL`] agents (1.25), so
    /// emergence cannot be counted in whole bees per cell without inventing or
    /// destroying a fifth of every cohort.
    #[serde(default)]
    emerge_acc: f32,
    feed_debt: f32,
    build_debt: f32,
    build_food: f32,
    ripen_acc: f32,
    /// Wax-capping effort carried between economy steps, so sealing a cell that
    /// costs several units of budget isn't lost to a small per-step allowance.
    cap_acc: f32,
    /// Pollen-curing effort carried between economy steps, so a cell of bee
    /// bread (worth several units of budget) isn't lost to a small per-step
    /// allowance. Defaulted for saves written before bee bread existed.
    #[serde(default)]
    bread_acc: f32,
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
    /// Food owed to the adult bees that the comb could not supply, carried
    /// until it is either paid off by fresh stores or paid for in bees.
    #[serde(default)]
    starve_debt: f32,
    /// Fractional pollen owed as adult upkeep, carried between economy steps.
    /// Adult bees (chiefly the younger house/nurse-age bees) eat pollen for
    /// their own protein, so a standing population is a modest but constant
    /// pollen sink even with no brood — which stops stored pollen piling up
    /// indefinitely and slowly draws the beebread hoard down over winter.
    #[serde(default)]
    adult_pollen_debt: f32,
    /// Measurement only (see [`crate::sim::stats`]): what the colony has taken
    /// in, eaten, reared and lost since the last daily rollover. Nothing in the
    /// simulation reads it, so it is never persisted — a save that reloads
    /// mid-day simply starts the day's tally again.
    #[serde(skip)]
    pub day: DayCounters,
    /// The completed previous day's counters, rolled over by
    /// `App::record_day`. This is what [`Hive::day_stats`] reports, so a
    /// reader always sees a whole day rather than a part of one.
    #[serde(skip)]
    pub prev_day: DayCounters,
}

fn default_hive_temp() -> f32 {
    BROOD_IDEAL
}

/// Ticks between looks at a fast-tier hive's foragers (ROADMAP §3): every bee is
/// stepped once per this many ticks rather than every tick. See
/// [`Hive::forage_span`].
pub const LOD_STEP: u64 = 10;

/// A disc about a hive in which every tile has been seen.
///
/// Every flight lifts the fog along its path, which means walking the hexes
/// under it. Around an established hive that ground was all seen long ago, and
/// the walk changes nothing; this lets a flight that stays inside the disc
/// skip it. The disc only grows, a ring at a time as scouting finishes each
/// one, and starts again if the world ever fogs a tile over or the hive moves.
#[derive(Clone, Copy, Debug, Default)]
pub struct SeenAround {
    /// Rings known to be all seen: every tile closer than this, in hexes.
    pub rings: i32,
    /// [`super::World::refogged`] when the rings were counted.
    refogged: u64,
    /// The tile the rings were counted about.
    pos: (i32, i32),
    /// Next tick to look whether another ring has been finished.
    next_look: u64,
}

impl SeenAround {
    /// How often to look for a newly finished ring, in ticks.
    const LOOK_EVERY: u64 = 100;
    /// No further out than this: a forager's reach.
    const MAX_RINGS: i32 = 48;

    /// Bring the count up to date with `world` around `pos`.
    pub fn update(&mut self, world: &super::World, pos: (i32, i32), tick: u64) {
        if world.refogged() != self.refogged || pos != self.pos {
            *self = SeenAround {
                refogged: world.refogged(),
                pos,
                ..Default::default()
            };
        }
        if tick < self.next_look {
            return;
        }
        self.next_look = tick + Self::LOOK_EVERY;
        while self.rings < Self::MAX_RINGS
            && super::hex::ring(pos.0, pos.1, self.rings)
                .iter()
                .all(|&(x, y)| world.nothing_to_reveal(x, y))
        {
            self.rings += 1;
        }
    }

    /// Whether every tile a straight flight from `a` to `b` crosses is seen,
    /// for a hive centred on `center`.
    ///
    /// A tile `k` hexes out has its centre at least `k·√3/2` away (tile centres
    /// are one apart), and a point lies within the circumradius (`1/√3`) of its
    /// own tile's centre. So a point closer than `rings·√3/2 − 1/√3` lies in a
    /// tile inside the disc, and a straight segment whose ends both do never
    /// leaves it.
    pub fn covers(&self, center: Vec2, a: Vec2, b: Vec2) -> bool {
        let safe = self.rings as f32 * 0.866 - 0.578 - 0.01;
        safe > 0.0 && center.dist(a) < safe && center.dist(b) < safe
    }
}

// Foraging tuning.
const FLIGHT_SPEED: f32 = 0.22;
/// Ticks a forager spends working blossoms to fill **one whole load**.
///
/// Trimmed so a round trip (travel + gathering + unload) fits comfortably
/// several times into a spring or summer day, giving foragers ~5 trips daily
/// and making house-bee unloading capacity worth having.
///
/// Stated per *load* rather than per unit (L1). It used to be per unit, with a
/// load being five of them, which meant a bigger [`CARRY_CAPACITY`] made every
/// trip proportionally slower — so at a finer comb scale, where a load is more
/// units for the same nectar, foraging income would never have scaled and the
/// colony would simply have starved. A bee's working day is a fact about the
/// bee, not about how the model chops her crop up.
const GATHER_TIME_PER_LOAD: f32 = 130.0;
/// Visits to blossoms a forager makes before her crop is full.
///
/// Scale-free: five stops is five stops however much nectar the model thinks
/// is in each of them. It is what turns [`GATHER_TIME_PER_LOAD`] into a tick
/// cost per visit and [`CARRY_CAPACITY`] into a mouthful per visit.
const GATHERS_PER_LOAD: f32 = 5.0;
/// Ticks one visit to a blossom takes (26 — unchanged at any scale).
const GATHER_TIME: u32 = (GATHER_TIME_PER_LOAD / GATHERS_PER_LOAD) as u32;
/// Nectar, pollen or water a forager carries home in one full crop, in units.
///
/// Scaled (L1): a unit is `0.83 / S` grams, and a bee's crop holds what a
/// bee's crop holds — ~40 mg of nectar for a real forager, 4.2 g for an agent
/// standing for ten of them, which is what five of today's units come to.
const CARRY_CAPACITY: f32 = store_units(5.0);
/// What a forager takes from a patch at one visit, in units — a fifth of a
/// crop.
///
/// This is also the smallest amount of forage worth a flight, and so the floor
/// under "does this patch have anything on it?" everywhere a bee asks (see
/// [`FlowerMemory::has_nectar`] and [`crate::sim::world::FlowerPatch`]). Those
/// tests used to be a bare `>= 1.0`, which quietly meant "a fifth of a crop"
/// only while a crop was five units; written this way they go on meaning a
/// mouthful at any scale.
pub const GATHER_BITE: f32 = CARRY_CAPACITY / GATHERS_PER_LOAD;
/// How long a forager spends visibly flying into or out of the resource
/// side-view near a tile, in ticks. Purely cosmetic: it sets the window over
/// which arriving bees descend to the flowers and departing bees climb away.
pub const SCENE_TRANSIT_TICKS: u64 = 240;
/// Characteristic spread (in tiles) of forage-target selection, setting the
/// outer cut-off of `patch_weight`: past roughly this far, a patch's odds fall
/// away sharply however good it looks.
const FORAGE_SPREAD: f32 = 4.0;
/// How far a forager will hop when the blossom it was working runs dry: rather
/// than trailing home half-loaded it drifts to a nearby patch that still has
/// forage on offer, but only within this radius of where it is standing.
const HOP_RADIUS: f32 = 8.0;
/// How far a scout sees, in hexes, from wherever it fetches up: every cell
/// within this many steps is lifted out of the fog, and the richest flower
/// among them is the one it works before heading home.
const SCOUT_SIGHT: i32 = 3;
/// How far a forager takes in the ground around the blossom she has landed on.
///
/// Without this a colony's picture of a flow is only ever as wide as the flight
/// lines crossing it: a scout cuts a single-tile corridor through a whole field
/// of bloom, every forager then flies straight down that corridor, and the body
/// of the flow either side is never noticed by anyone.
const FORAGER_SIGHT: i32 = 1;
/// How many forage sites a colony keeps in mind at once.
///
/// A colony works a handful of patches at a time rather than everything it has
/// ever flown over, and the cap keeps the per-forager choice scan short — it is
/// walked whenever a bee picks where to go. When it overflows, the stalest news
/// is dropped first.
const MAX_KNOWN_FLOWERS: usize = 96;
/// How many stocked sites a colony needs in mind before it counts itself well
/// supplied, and stops sending scouts over the horizon.
const SITES_FOR_CONFIDENCE: f32 = 20.0;
/// The share of its permitted scouting range a well-supplied colony still uses.
///
/// Never zero: even a colony sitting on a heavy flow keeps filling in the fog
/// close to home, because that is where it will look first when the flow ends.
const SCOUT_NEAR_FRAC: f32 = 0.3;

/// One forage site as the colony remembers it: what a bee last found there, and
/// when. See [`Hive::known_flowers`].
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct FlowerMemory {
    pub tile: (i32, i32),
    /// Nectar and pollen in units, as of the last visit — not as they are now.
    pub nectar: f32,
    pub pollen: f32,
    /// The tick a bee last looked.
    pub seen: u64,
}

impl FlowerMemory {
    /// Whether the patch, as last seen, held a mouthful worth flying to — see
    /// [`GATHER_BITE`].
    pub fn has_nectar(&self) -> bool {
        self.nectar >= GATHER_BITE
    }
    pub fn has_pollen(&self) -> bool {
        self.pollen >= GATHER_BITE
    }
    /// Whichever of the two the forager is after.
    pub fn of(&self, pollen: bool) -> f32 {
        if pollen { self.pollen } else { self.nectar }
    }
    pub fn has(&self, kind: Resource) -> bool {
        match kind {
            Resource::Pollen => self.has_pollen(),
            _ => self.has_nectar(),
        }
    }
}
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
const WATER_RESERVE_CAP: usize = 40;

// Colony tuning.
const ECON_INTERVAL: u64 = 25;
/// Most adult workers a colony can hold — a strong summer colony at full size,
/// roughly a tenth of a real one's numbers.
///
/// This is a *yardstick*, not a cap: it is what "a full colony" means for
/// crowding and swarm thresholds. Nothing is discarded at it. The hard limit
/// is [`POP_SAFETY_CAP`].
///
/// **Not scaled by the comb scale factor** (L1), despite the work package's
/// table marking it so. A bee agent stands for
/// [`REAL_BEES_PER_AGENT`] real bees, which is an abstraction of the *colony*,
/// not of the comb; chopping the grid finer does not add bees. L2's own table
/// agrees — it keeps the starter colony, the nucleus and the per-box crowding
/// threshold at the same agent counts at S = 4.
const MAX_POP: usize = 5000;
/// The one real ceiling on the bee list, and a performance guard rather than a
/// biological statement.
///
/// Before S2 emergence simply stopped at [`MAX_POP`], throwing away bees the
/// colony had already spent three weeks of honey and pollen rearing — so a
/// strong colony's books never balanced and it could never show the cost of
/// over-reaching. Three times the yardstick is far beyond anything the laying
/// regulation can reach, so it should never bind; when it does, the colony
/// says so.
const POP_SAFETY_CAP: usize = 3 * MAX_POP;
/// Workers in the starter colony a new game (or a new apiary) begins with —
/// about a tenth of a strong colony, the size of a real nucleus.
const STARTER_BEES: usize = 500;
/// Radius, in cells, of the starter colony's brood ball on each brood frame.
const STARTER_BROOD_RADIUS: f32 = 13.0;
/// Frames of drawn comb the starter colony comes on, centred in the box; the
/// rest are bare foundation for it to grow into.
const STARTER_DRAWN_FRAMES: usize = 6;
/// How quickly the starter colony's drawn comb shrinks from the centre frames
/// outward, per frame, so the outer drawn frames are only mostly drawn.
const STARTER_COMB_FALLOFF: f32 = 0.12;
/// Frames of comb, brood and stores a bought nucleus colony comes on.
pub const NUC_FRAMES: usize = 4;
/// Workers covering a bought nucleus colony's frames — half the starter
/// colony, but enough to keep its brood warm (see `CLUSTER_FULL`).
pub const NUC_BEES: usize = 250;
/// Radius, in cells, of a nucleus colony's brood ball on each brood frame.
const NUC_BROOD_RADIUS: f32 = 9.0;
/// Adult life of a bee reared in the brood-rearing season, in **real days**.
///
/// A summer worker is worn out by foraging within a few weeks: Winston 1987,
/// *The Biology of the Honey Bee*, ch. 4 and 12 gives 15–38 days of adult life
/// through the active season (cited from the work package; not independently
/// verified here). The band used here is 25–45 days, a little longer at both
/// ends, because until S9 adds flight wear every bee in the model lives the
/// same sheltered life — there is nothing yet to shorten a hard-working
/// forager's span relative to a house bee's, so the *mean* (≈35 days) is what
/// has to be right rather than the floor.
const SUMMER_LIFE_MIN_DAYS: f32 = 25.0;
const SUMMER_LIFE_MAX_DAYS: f32 = 45.0;
/// Adult life of a winter bee (the *diutinus* caste), in **real days**.
///
/// A bee reared into a broodless autumn does not forage and does not feed
/// larvae; she lays down vitellogenin and fat body instead and lives through
/// to spring. Fluri, P. et al. (1982), "Changes in weight of the pharyngeal
/// gland and haemolymph titres of juvenile hormone, protein and vitellogenin
/// in worker honey bees", *Journal of Insect Physiology* 28: 61–68, is the
/// measurement behind that physiology; Amdam, G. V. & Omholt, S. W. (2002),
/// "The regulatory anatomy of honeybee lifespan", *Journal of Theoretical
/// Biology* 216: 209–228, is the model that ties the long life to not nursing.
/// Both are cited from the work package rather than read here. Five to eight
/// months is the span those give, so 150–240 days.
const WINTER_LIFE_MIN_DAYS: f32 = 150.0;
const WINTER_LIFE_MAX_DAYS: f32 = 240.0;
/// What is left of an overwintered bee's span once brood rearing resumes, as a
/// fraction of what she had.
///
/// The long life is conditional, not a gift: Amdam & Omholt 2002 make the
/// point that it is *not nursing* that preserves her. Once there are larvae to
/// feed, her vitellogenin goes into brood food and she ages like any summer
/// bee — which is why the overwintered bees fade out over the spring build-up
/// and the colony is entirely new by midsummer. Cutting what remains, rather
/// than clamping the whole cohort to one date, keeps the spread of ages the
/// autumn put there.
const WINTER_BEE_SPRING_WEAR: f32 = 0.35;
/// Open brood (real cells) per real adult bee that marks a nest in full work.
///
/// One number, read twice a year in opposite directions, because it is one
/// fact about the colony: there is brood to nurse, or there is not.
///
/// - On a **shortening** day, falling below it is the cue that makes a winter
///   bee. The cue a real colony uses is the state of the nest and the length
///   of the day, not the date (Fluri 1982): a colony still rearing hard in May
///   makes short-lived bees, and one winding down in March makes long-lived
///   ones.
/// - On a **lengthening** day, rising above it is the cue that the build-up
///   has started and the overwintered bees are back at work (see
///   [`WINTER_BEE_SPRING_WEAR`]).
///
/// At the summer peak a colony here carries ≈0.4 open-brood cells per bee, so
/// this is a nest down to a quarter of its working load. It is calibrated:
/// it sets how much of the autumn's emergence becomes the winter cluster, and
/// so the winter low as a share of the summer peak (S0 target T1).
const BROOD_WORKING_PER_BEE: f32 = 0.10;
/// The multiplier pre-S2 saves applied to an autumn or winter bee's lifespan.
/// Only [`Hive::migrate_life_cycle`] uses it, to read an old bee's span back
/// off its old band.
const WINTER_BEE_LIFESPAN_MULT_LEGACY: f32 = 3.5;
/// Honey a single bee eats per day, in units.
///
/// Derived from what a winter has to cost rather than from a bee's appetite,
/// because the colony is abstracted and its larder is not: `MAX_POP` is 5,000
/// against a real colony's ~50,000, while a four-box hive still holds a
/// realistic crop. Measured across seeds (at the old 2,800-bee cap, where this
/// was 0.20): at 0.05 a colony burned ~2% of its stores over winter and could
/// be stripped bare without noticing; at 0.35 it burned 99% and even an
/// unharvested year was marginal. Here it eats roughly a third of a good crop
/// getting through to spring, so taking the honey is a decision with a real
/// cost on the other side of it. Scaled with the cap so a colony as a whole
/// eats what it did when it had fewer, hungrier bees.
///
/// Written through [`store_units`] (L1): the 0.11 was measured in units of the
/// 560-cell grid, where a unit is 0.83 g, so it is 91 mg of honey a day for an
/// agent standing for ten bees — about 9 mg a bee. A finer comb makes a unit
/// lighter without making a bee hungrier, so the count has to grow with the
/// scale factor to buy the same breakfast.
pub(crate) const FEED_PER_BEE_DAY: f32 = store_units(0.11);
/// How long a bee lasts on an empty larder before it dies, in days.
///
/// Honey is not a comfort the colony can simply go without. A cluster with
/// nothing in the comb starves within days — which is what makes taking the
/// crop a real decision rather than a bookkeeping entry, and what a beekeeper
/// is buying off when they feed syrup.
const STARVE_GRACE_DAYS: f32 = 2.0;
/// Temperature at/above which no extra food is burned for warmth.
const COMFORT_TEMP: f32 = 18.0;
/// Degrees below comfort that double the colony's food consumption.
const COLD_FEED_SCALE: f32 = 14.0;
/// Eggs a good queen lays in a **real** day at full tilt.
///
/// 1,500–2,000 a day is the standard figure for a prolific Italian queen at
/// the spring peak (Winston 1987 ch. 12; cited from the work package). 1,750 is
/// the middle of it. Everything else about the brood nest follows from this
/// number and the development time: 1,750 eggs a day held for 21 days is
/// ≈36,750 cells of brood standing at the peak, which is the 30,000–40,000 the
/// literature gives.
const REAL_EGGS_PER_DAY: f32 = 1_750.0;
/// Peak laying in the simulation's own units: **sim cells per game-day**
/// (≈1,065 today).
///
/// The queen's rate is a real rate, so it converts twice — once for the
/// calendar (a game-day is [`REAL_DAYS_PER_GAME_DAY`] of her days) and once
/// for the comb (one sim cell is [`REAL_CELLS_PER_SIM_CELL`] of her cells).
/// Before S2 this was a flat 500 a game-day behind a player slider, which is
/// neither a real rate nor a thing a beekeeper can set.
pub(crate) const MAX_EGGS_DAY: f32 =
    REAL_EGGS_PER_DAY * REAL_DAYS_PER_GAME_DAY / REAL_CELLS_PER_SIM_CELL;

// --- the four factors that regulate laying ---------------------------------
//
// Laying is `MAX_EGGS_DAY × D × P × N × F`. Nothing the player sets appears in
// it: a queen's rate is set by the season, the pollen coming in, the nurses
// available to raise what she lays, and the food in the comb.

/// Weight on the *level* of day length in the seasonal laying drive **D**.
///
/// Photoperiod is the colony's calendar — it is the one cue available inside a
/// dark cavity — and brood rearing tracks it with a lead, rising before the
/// solstice and falling after it. Tuned so **D** reaches 1.0 across October and
/// November, the Tasmanian lowland build-up.
const LAY_DRIVE_DAYLIGHT: f32 = 0.85;
/// Weight on the *trend* of day length in **D**: positive while the days are
/// lengthening, negative while they shorten.
///
/// This is what makes the drive asymmetric about the solstices, and it is why a
/// colony is building hard in September on a nine-and-a-half-hour day but
/// winding down in March on the same day length. Without it the model would
/// rear as much brood in autumn as in spring.
const LAY_DRIVE_TREND: f32 = 0.30;
/// The floor under **D**: a queenright colony never stops laying outright, it
/// only slows to a handful of cells. Tasmanian lowland colonies rarely go
/// completely broodless, which is why there is brood to find in August.
const LAY_DRIVE_FLOOR: f32 = 0.08;
/// Real days the trend in **D** is measured over.
const LAY_DRIVE_TREND_DAYS: f32 = 10.0;

/// Real days of pollen income the brood decision smooths over, and the time
/// constant of [`Hive::pollen_fresh`]'s decay.
///
/// A colony reads the flow it is on now, not the one it was on a month ago;
/// five days is about how long a pollen flow has to hold before the nest
/// responds to it.
const POLLEN_FRESH_DAYS: f32 = 5.0;
/// Weight on fresh pollen income against standing bee bread in the pollen
/// drive **P**.
///
/// Fresh pollen is worth more than stored: the July–August brood restart in
/// Tasmania runs on wattle and gorse coming in the door, at a time of year
/// when what is left in the combs is not much.
const POLLEN_FRESH_WEIGHT: f32 = 1.0;
/// Half-saturation point of **P**: the pollen supply (stores plus fresh
/// income, both as multiples of the colony's daily draw × [`POLLEN_TARGET_DAYS`])
/// at which the queen lays at half her pollen-limited rate. Saturating rather
/// than linear, so a colony sitting on full beebread combs is not laying ten
/// times as hard as one that is merely comfortable.
const POLLEN_DRIVE_HALF: f32 = 0.5;

/// Real open-brood cells one real *nurse* can tend, as a **capability**.
///
/// Two separately sourced numbers make this one, and neither is fitted to any
/// target in the calibration suite, so that the suite stays an independent
/// check.
///
/// 1. **Larvae one nurse can feed: 2.** A worker larva receives on the order
///    of 1,300 feeding visits over her six larval days (Winston 1987 ch. 4),
///    and a nurse's working day leaves her able to carry that for two to three
///    larvae at once; the lower end is taken. Which bees count as nurses is
///    the separate question answered by [`NURSE_AGE_FIRST_DAYS`].
/// 2. **Open cells per larva: 9/6.** The cap is applied to open brood, which
///    is nine of the twenty-one days, but the three egg days need no feeding
///    at all. A nurse who can feed two larvae is therefore standing over three
///    open cells.
///
/// It is tempting to read the figure straight off a peak colony instead —
/// Winston 1987 ch. 4 gives 40,000–60,000 adults carrying 13,000–17,000 open
/// cells, against roughly 30% of adults in the nurse window, which is about
/// *one* cell per nurse. That reading was tried and it collapses the colony,
/// for a reason worth writing down: in this model the constant **is** the
/// growth factor. With adult life `L`, nurses are `9/L` of the colony, the cap
/// puts open brood at `c × 9A/L`, laying is a ninth of that, and a bee laid
/// today is an adult for `L` days — so next generation's adults are `c ×` this
/// generation's, whatever `L` is. A peak colony is by definition the one that
/// has *stopped* growing, so reading `c` off it pins the model at exact
/// replacement and the first bad week kills it. The capability is the ceiling;
/// the equilibrium is what the other factors do to it.
///
/// This replaces a figure of 2.5 cells per *bee at home*, which was loose
/// enough that the factor it governs never once bound in a two-year run.
const OPEN_BROOD_PER_NURSE: f32 = 3.0;
/// Adult age, in real days, at which the brood-food (hypopharyngeal) glands
/// have developed far enough to feed larvae.
///
/// Winston 1987 ch. 6, temporal polyethism: a worker spends her first days on
/// cell cleaning, her glands come up over days two to three, she nurses
/// through the middle of her second week, and the glands then regress as she
/// moves on to wax, receiving, guarding and finally foraging.
const NURSE_AGE_FIRST_DAYS: f32 = 3.0;
/// Adult age, in real days, by which the brood-food glands have regressed and
/// the bee has moved on from nursing (see [`NURSE_AGE_FIRST_DAYS`]).
const NURSE_AGE_LAST_DAYS: f32 = 12.0;
/// Fraction of the nurse cap over which **N** tapers to zero, so the queen
/// eases off as the nest fills rather than slamming shut at the line.
const NURSE_SOFT_FRAC: f32 = 0.25;
/// How far apart, in comb-cell widths, adjacent frames sit when measuring the
/// brood ball's spread across the frame stack (see `nest_dist`). Small enough
/// that a strong nest bulges across four or more frames, large enough that she
/// still fills the central frames' cores before the flanking ones.
const FRAME_GAP: f32 = 5.0;

/// Which kind of open (uncapped) food a storing pass is carrying.
///
/// It names the one candidate plane a part-filled cell of that kind lives in,
/// so a top-up search can ask the bitmap directly instead of testing cells. A
/// new open-store kind needs a variant here, a `P_PARTIAL_…` plane, and a line
/// in `interior::plane_mask`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OpenStore {
    Nectar,
    Syrup,
}

impl OpenStore {
    /// The plane holding part-filled cells of this kind — the cells a storing
    /// bee may top up.
    fn partial_plane(self) -> usize {
        match self {
            OpenStore::Nectar => P_PARTIAL_NECTAR,
            OpenStore::Syrup => P_PARTIAL_SYRUP,
        }
    }
}

/// How strongly the queen prefers to lay near where she already stands on her
/// current face, as nest-distance per cell of walk (carved out of the
/// `FRAME_GAP` stay bonus). Small enough that the brood still grows as a
/// rounded ball, large enough to break ties around its rim in her favour.
const LAY_REACH: f32 = 0.3;
/// Walk distance (cells) past which `LAY_REACH` stops adding up, so the pull
/// only orders nearby cells and never stretches the brood ball out of shape.
const LAY_REACH_MAX: f32 = 8.0;
/// Comb cells each house bee on building duty draws per day.
///
/// A count of *sim* cells, so it moves with the comb scale (L1): a bee that
/// drew five of the old 12.5-real-cell squares a day was drawing ~62 real
/// cells, and it has to go on drawing ~62 of them however finely the grid
/// chops them up. (The real figure behind it is a practitioner's one — a
/// strong colony on a flow draws a deep frame in a day or two — rather than a
/// measured per-bee rate.)
const BUILD_PER_BUILDER_DAY: f32 = comb_cells(5.0);
/// Nurse rations fed to each open larva per day. Pollen is the protein source
/// and honey the carbohydrate, so a spell of larvae puts a real, ongoing draw
/// on the pollen stores (the colony's usual pollen bottleneck) as well as the
/// honey. Eggs and capped brood aren't fed — only larvae eat.
///
/// These two do **not** move with the comb scale, and that is not an
/// oversight. A larva here is one sim *cell* of larvae, worth
/// [`REAL_CELLS_PER_SIM_CELL`] real grubs, while a unit is worth
/// `0.83 / S` grams: a finer comb puts fewer grubs behind each ration and
/// fewer grams behind each unit by exactly the same factor, and the two
/// cancel. Every per-real-cell and per-real-bee cost in the model is of this
/// kind (see [`crate::sim::scale::S`]).
const NURSE_POLLEN_PER_LARVA_DAY: f32 = 0.54;
const NURSE_HONEY_PER_LARVA_DAY: f32 = 0.36;
/// Pollen eaten by each adult bee per day as its own protein upkeep. Far
/// smaller than the nurses' per-larva ration, but it applies to the whole
/// standing population, brood or no brood, so it is the sink that keeps stored
/// pollen from piling up without bound. Non-fatal: if the pollen runs out the
/// adults simply go without (they can coast on honey), so this never starves
/// the colony the way a broodless pollen famine never kills bees in reality.
///
/// Unlike the nurse rations above this *is* scaled (L1): its denominator is a
/// bee agent, not a comb cell, so there is nothing to cancel the shrinking
/// unit. 0.017 pollen units is ≈2.2 mg of bee bread a day for ten bees.
pub(crate) const ADULT_POLLEN_PER_BEE_DAY: f32 = store_units(0.017);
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
/// Food fill (a multiple of `FOOD_TARGET_DAYS`) at or below which the queen
/// stops laying altogether; laying ramps back to full as stores reach target.
const BROOD_FOOD_FLOOR: f32 = 0.2;
/// Pollen fill below which an inspection reports the brood as short of pollen.
const POLLEN_SHORT_FILL: f32 = 0.5;
/// Seasonal drive **D** above which the colony behaves as though it is in the
/// brood-rearing season: house bees keep the queen's nest clear of nectar, and
/// an inspection may report the brood short of pollen. Below it the colony is
/// winding down and backfills the nest for winter, as a real one does.
pub(crate) const LAY_SEASON_DRIVE: f32 = 0.2;
const FOOD_TARGET_DAYS: f32 = 10.0;
const FORAGE_AUTO_STRENGTH: f32 = 0.5;
/// Honey/nectar burned to secrete the wax for one comb cell. Drawing fresh comb
/// is a real investment in stores — it costs several times what a cell can go on
/// to hold — but not the crippling ten-to-one drain that a literal honey:wax
/// mass ratio would impose (a comb cell is reused for years and holds far more
/// than its own wax in honey over its life), which starved the colony faster
/// than it could build up.
///
/// Per *cell built*, so it does not move with the comb scale, for the same
/// reason the nurse rations above don't: a finer sim cell is less wax and a
/// unit is less honey, in the same proportion. **The review holds this value
/// itself to be wrong** — it argues for ≈1.8 units, i.e. a cell's wax costing
/// about 0.3 of a cell of honey rather than 0.67 — but correcting it is S6's
/// job, not L1's, and S6 has not merged. Left at today's figure so that S = 1
/// stays a strict no-op.
pub(crate) const FOOD_PER_COMB: f32 = 4.0;
/// Days of the colony's adult ration that builders leave in the comb. Wax is
/// made from a nectar flow or plentiful stores; bees don't draw comb out of
/// their last few days of food, so a hungry colony stops building rather than
/// starving itself.
const BUILD_RESERVE_DAYS: f32 = 10.0;
const HALL_CAP: usize = 14;
/// The temperature the colony regulates the brood nest toward (°C).
const BROOD_IDEAL: f32 = 35.0;
/// Safe brood band. When the internal nest temperature strays outside this,
/// developing brood is damaged — chilled below `BROOD_MIN`, cooked above
/// `BROOD_MAX`.
pub(crate) const BROOD_MIN: f32 = 32.0;
pub(crate) const BROOD_MAX: f32 = 38.0;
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
/// no extra benefit. Deliberately modest so that small colonies (a bought
/// nucleus or a just-split one) can still keep their nest warm; a big colony
/// simply saturates this, which is fine — extra bees don't heat harder.
const CLUSTER_FULL: f32 = 250.0;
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
/// How far (in display-scaled cells of comb reach) each frame's comb lags the
/// frame inside it. The two centre frames are started first; each next frame
/// out begins once the comb beside it hangs about this far from the top bar.
const BUILD_OUTER_LAG: f32 = 6.0;
/// How far (in the same reach units) each box's comb lags the box below once
/// that box has passed `BOX_BUILD_THRESHOLD`. Bees draw upward into the warm
/// space over the brood rather than finishing the cold outer frames below, so
/// a super's centre is started well before the bottom box's flanks are done.
const BUILD_BOX_LAG: f32 = 12.0;

/// Cached comb-building targets for a run of [`Hive::build_one_planned`]
/// calls: each frame's next cell and its reach, or `None` until computed.
#[derive(Default)]
struct BuildPlan {
    targets: Vec<Option<Option<BuildTarget>>>,
}

/// A bare cell to draw next and its reach from the middle of the top bar.
type BuildTarget = ((usize, usize), f32);

/// Minimum ticks between swarms so a colony can't split repeatedly.
pub(crate) const SWARM_COOLDOWN: u64 = 5 * TICKS_PER_DAY;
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
/// in store units.
///
/// 180 cells of the baseline grid filled to `CELL_UNITS` — about a third of a
/// deep frame, ≈0.9 kg of honey, which is the few days' food a prime swarm
/// leaves behind it and carries in its own crops. Stated as a count of cells
/// of honey and converted through [`comb_cells`] so it goes on meaning 0.9 kg
/// when the grid is chopped finer; the half is there so the truncation back to
/// a whole unit rounds rather than floors.
pub(crate) const SWARM_FOOD_FLOOR: u32 = (comb_cells(180.0) * CELL_UNITS + 0.5) as u32;
/// Fraction of the colony that leaves with the old queen when it swarms.
pub(crate) const SWARM_LEAVE_FRAC: f32 = 0.5;

/// How long a freshly split colony goes without a laying queen before one
/// quietly starts (half a season). Buying a queen clears it immediately.
pub const QUEENLESS_TICKS: u64 = 5 * TICKS_PER_DAY;

/// How far a frame sits from its box's centre line (0 = central frames, larger
/// = outer frames). Used to pack stores from the outside in and to draw fresh
/// comb from the centre of a box outward.
fn frame_outerness(fi: usize) -> f32 {
    ((fi % FRAMES_PER_BOX) as f32 - (FRAMES_PER_BOX as f32 - 1.0) / 2.0).abs()
}

/// Lifespan for a bee emerging now, in ticks.
///
/// The caste is decided by what the colony is doing, not by the date: a bee
/// reared on a shortening day into a nest that has all but stopped gets the
/// long *diutinus* life, and one reared into a working nest gets a summer
/// worker's few weeks (see [`BROOD_WORKING_PER_BEE`]).
fn birth_lifespan(winter_bee: bool, rng: &mut impl Rng) -> u64 {
    let (lo, hi) = if winter_bee {
        (WINTER_LIFE_MIN_DAYS, WINTER_LIFE_MAX_DAYS)
    } else {
        (SUMMER_LIFE_MIN_DAYS, SUMMER_LIFE_MAX_DAYS)
    };
    real_days(rng.random_range(lo..hi))
}

/// The seasonal laying drive **D**, `0..=1`, from the length of the day and
/// which way it is going.
///
/// Photoperiod is the only calendar a colony inside a dark cavity has, and
/// brood rearing leads it: the nest is growing through September on days
/// barely longer than June's, and shutting down through March on days the same
/// length as September's. Mixing the day-length *level* with its *trend* is
/// what reproduces that asymmetry; a function of day length alone would make
/// autumn a mirror of spring.
///
/// The day-length figure is S1's own astronomical one
/// ([`day_length_hours`] at [`REF_LAT`]), so the drive is tied to the same sun
/// the foragers fly under.
pub(crate) fn laying_drive(clock: &Clock) -> f32 {
    let (level, trend) = photoperiod(clock);
    (LAY_DRIVE_DAYLIGHT * level + LAY_DRIVE_TREND * trend + LAY_DRIVE_FLOOR).clamp(0.0, 1.0)
}

/// Where the year stands at [`REF_LAT`]: the day length as a fraction of the
/// span between the year's shortest and longest day, and which way it is going
/// over a [`LAY_DRIVE_TREND_DAYS`] window, as a fraction of the fastest change
/// the year holds. Both are `-1..=1` (the level `0..=1`).
fn photoperiod(clock: &Clock) -> (f32, f32) {
    let (shortest, longest, trend_scale) = *photoperiod_bounds();
    let doy = clock.real_day_of_year();
    let len = day_length_hours(REF_LAT, doy);
    let prev = day_length_hours(REF_LAT, doy - LAY_DRIVE_TREND_DAYS);
    let span = (longest - shortest).max(1e-3);
    (
        ((len - shortest) / span).clamp(0.0, 1.0),
        ((len - prev) / trend_scale).clamp(-1.0, 1.0),
    )
}

/// True while the days are drawing in — midsummer through to midwinter.
///
/// This is the half of the year in which a colony winds down, and it is one of
/// the two cues that make a *diutinus* bee: shortening days plus a brood nest
/// that has stopped growing (Fluri 1982). Taking the trend rather than a date
/// keeps the cue on the same sun the foragers fly under, and keeps it correct
/// in a hemisphere where "autumn" is March.
pub fn season_closing(clock: &Clock) -> bool {
    photoperiod(clock).1 < 0.0
}

/// The year's shortest and longest day at [`REF_LAT`], and the largest
/// day-length change across a [`LAY_DRIVE_TREND_DAYS`] window anywhere in the
/// year (which falls at an equinox). All three are pure functions of latitude,
/// so they are swept out of the year once and cached rather than hard-coded:
/// in the southern hemisphere the solstices sit the opposite way round from the
/// northern convention, and a sweep cannot get that backwards.
fn photoperiod_bounds() -> &'static (f32, f32, f32) {
    static BOUNDS: std::sync::OnceLock<(f32, f32, f32)> = std::sync::OnceLock::new();
    BOUNDS.get_or_init(|| {
        let (mut shortest, mut longest, mut scale) = (f32::MAX, f32::MIN, 0.0f32);
        for d in 0..365 {
            let doy = d as f32;
            let len = day_length_hours(REF_LAT, doy);
            shortest = shortest.min(len);
            longest = longest.max(len);
            scale = scale.max((len - day_length_hours(REF_LAT, doy - LAY_DRIVE_TREND_DAYS)).abs());
        }
        (shortest, longest, scale.max(1e-3))
    })
}

/// A box lifted clean off a hive — its frames, the timber it is built from,
/// and where the queen was standing in it if she rode up with it.
///
/// Lifting a box off is the one hive operation that cannot be expressed as
/// a frame move: a super of honey is eight frames the beekeeper never
/// handles individually, and restacking boxes (nadiring a super, taking the
/// crop off, evening two colonies up) is the gesture the whole stack is
/// built around.
#[derive(Debug)]
pub struct LiftedBox {
    pub frames: Vec<Frame>,
    pub material: Material,
    pub probe: Option<crate::sim::observation::Probe>,
    /// Which frame of the box (0-based) the queen was on, if any. Only ever
    /// set when a box is restacked on its own hive; she never travels to
    /// another colony this way.
    pub queen_slot: Option<usize>,
}

impl Hive {
    /// An empty colony shell: one deep box of bare foundation, no bees, no
    /// stores or brood, queenright. Shared by [`Hive::new`] (which seeds a
    /// lived-in starter colony on top) and [`Hive::new_split`] (which leaves it
    /// bare and queenless for a freshly split nucleus).
    fn empty(pos: (i32, i32), now: u64) -> Self {
        Hive {
            work_id: 0,
            split_sequence: 0,
            forage_storage_blocked: false,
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
            last_pollen: None,
            bees: Vec::new(),
            settings: SeasonalSettings::default(),
            known_flowers: Vec::new(),
            flower_ads: ahash::AHashMap::new(),
            hall_bees: Vec::new(),
            work_spots: Vec::new(),
            snap: Vec::new(),
            snap_frame: usize::MAX,
            queen_anim: QueenAnim::default(),
            banner_pending: None,
            log: Vec::new(),
            now,
            foraged_to: now,
            seen_around: SeenAround::default(),
            water: 0,
            water_source: None,
            bound_for: None,
            reorient_until: 0,
            hive_temp: BROOD_IDEAL,
            brood_temp: BROOD_IDEAL,
            brood_loss_debt: 0.0,
            last_swarm: 0,
            queenless_until: None,
            queen: Queen::default(),
            swarms_issued: 0,
            swarm_out: None,
            drones: DronePool::default(),
            obs: Observation::default(),
            pollen_short: false,
            lay_debt: 0.0,
            pollen_fresh: 0.0,
            emerge_acc: 0.0,
            feed_debt: 0.0,
            build_debt: 0.0,
            build_food: 0.0,
            ripen_acc: 0.0,
            cap_acc: 0.0,
            bread_acc: 0.0,
            nurse_pollen_debt: 0.0,
            nurse_food_debt: 0.0,
            brood_starve_debt: 0.0,
            starve_debt: 0.0,
            adult_pollen_debt: 0.0,
            day: DayCounters::default(),
            prev_day: DayCounters::default(),
        }
    }

    pub fn new(pos: (i32, i32), now: u64, rng: &mut impl Rng) -> Self {
        let mut hive = Hive::empty(pos, now);
        hive.add_starter_bees(STARTER_BEES, rng);
        hive.seed(rng);
        hive.recount();
        hive
    }

    /// A bought nucleus colony: [`NUC_FRAMES`] fully drawn frames hung in the
    /// middle of an otherwise bare deep box — two of brood ringed with pollen
    /// and nursery syrup, flanked by a food frame either side — with
    /// [`NUC_BEES`] workers and a mated laying queen on the brood. Smaller than
    /// a starter colony, but queenright and laying from the day it is hived.
    pub fn new_nucleus(pos: (i32, i32), now: u64, rng: &mut impl Rng) -> Self {
        let mut hive = Hive::empty(pos, now);
        hive.add_starter_bees(NUC_BEES, rng);
        let first = BROOD_FRAMES[0] - (NUC_FRAMES - BROOD_FRAMES.len()) / 2;
        for fi in first..first + NUC_FRAMES {
            hive.frames[fi].cells.fill(Cell::Comb);
            if BROOD_FRAMES.contains(&fi) {
                hive.paint_brood_frame(fi, NUC_BROOD_RADIUS, rng);
            } else {
                hive.paint_food_frame(fi, rng);
            }
        }
        hive.queen_frame = BROOD_FRAMES[0];
        hive.selected_frame = BROOD_FRAMES[0];
        hive.queen = Queen::bought(QueenGrade::Standard, rng.random(), now);
        hive.provision_nursery_feed();
        hive
    }

    fn provision_nursery_feed(&mut self) {
        // Purchased stores are nursery feed, not a subsidised harvest. Retain
        // every unit of carbohydrate and all brood/pollen/drawn comb; syrup
        // already feeds bees without ripening or being sold as honey.
        for frame in &mut self.frames {
            for cell in &mut frame.cells {
                if cell.is_honey() || cell.is_nectar() {
                    *cell = Cell::Syrup(cell.amount());
                }
            }
        }
        self.recount();
    }

    /// Add `n` adult workers to a colony that is being *created* rather than
    /// reared — a starter colony, or a nucleus bought in a box.
    ///
    /// Two things these bees need that a reared bee gets for free.
    ///
    /// **A caste.** Every bee here used to be made a summer bee, which meant a
    /// nucleus hived on 1 June arrived as a boxful of 25-to-45-day bees in the
    /// middle of a Tasmanian winter, standing next to a parent colony that was
    /// entirely *diutinus*. They are cast by the same cue the reared path uses
    /// — [`season_closing`] — paired, in place of the reared path's
    /// open-brood-per-bee reading, with the seasonal drive itself: a colony
    /// conjured into existence has no brood-nest history to read, so the nest
    /// it *would* have had is taken from [`laying_drive`] against the same
    /// [`LAY_SEASON_DRIVE`] threshold the laying code uses for "in season".
    /// Shortening days over a nest the season has closed down is Fluri's pair
    /// of cues, stated in the only terms a created colony has.
    ///
    /// **An age spread.** They used to be born, every one of them, on the tick
    /// the colony came into being: one synchronous cohort that then died as a
    /// block, which is why a young colony's population used to slosh. Each bee
    /// is instead placed at a uniform random point through her own lifespan,
    /// the stationary age distribution a real colony holds, so the colony
    /// starts with nurses, foragers and old bees in the proportions it should
    /// have and turns over smoothly from the first day.
    fn add_starter_bees(&mut self, n: usize, rng: &mut impl Rng) {
        let center: Vec2 = self.pos.into();
        let now = self.now;
        let clock = Clock { tick: now };
        let winter = season_closing(&clock) && laying_drive(&clock) < LAY_SEASON_DRIVE;
        for i in 0..n {
            let lifespan = birth_lifespan(winter, rng);
            let age = (rng.random_range(0.0..1.0) * lifespan as f32) as u64;
            let born = now.saturating_sub(age);
            self.bees.push(Bee {
                pos: center,
                state: BeeState::InHive {
                    until: now + (i as u64) * 8,
                },
                carry: 0.0,
                carry_kind: Resource::Nectar,
                born,
                dies: born + lifespan,
                news: None,
                winter,
            });
        }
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

    /// A swarm hived into a box of bare foundation: `bees` adults and the
    /// queen that left with them, and not a cell of comb, brood or stores.
    /// Everything has to be drawn and gathered from scratch.
    pub fn from_swarm(
        pos: (i32, i32),
        now: u64,
        bees: usize,
        queen: Queen,
        rng: &mut impl Rng,
    ) -> Self {
        let mut hive = Hive::empty(pos, now);
        hive.add_starter_bees(bees.min(MAX_POP), rng);
        hive.queen = queen;
        hive.recount();
        hive
    }

    /// A wild colony cut out of its cavity: `bees` adults, `frames` of its
    /// comb tied into frames (brood in the middle, food either side), and its
    /// queen if she survived the job. A colony that lost her is queenless and
    /// rearing a daughter, as a split is.
    pub fn from_cutout(
        pos: (i32, i32),
        now: u64,
        bees: usize,
        frames: usize,
        queen: Result<Queen, Queen>,
        drones: DronePool,
        rng: &mut impl Rng,
    ) -> Self {
        let mut hive = Hive::empty(pos, now);
        hive.drones = drones;
        hive.add_starter_bees(bees.min(MAX_POP), rng);
        let frames = frames.clamp(BROOD_FRAMES.len(), NUM_FRAMES);
        let first = (BROOD_FRAMES[0] + 1).saturating_sub(frames.div_ceil(2));
        let first = first.min(NUM_FRAMES - frames);
        for fi in first..first + frames {
            hive.frames[fi].cells.fill(Cell::Comb);
            if BROOD_FRAMES.contains(&fi) {
                hive.paint_brood_frame(fi, NUC_BROOD_RADIUS, rng);
            } else {
                hive.paint_food_frame(fi, rng);
            }
        }
        match queen {
            Ok(q) => hive.queen = q,
            Err(mother) => {
                let until = now + QUEENLESS_TICKS;
                hive.queenless_until = Some(until);
                hive.queen = mother.daughter(until, drones.traits);
            }
        }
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
    /// queenless period immediately. In a queenright colony she replaces the
    /// queen that was there.
    pub fn requeen(&mut self, queen: Queen) {
        self.queenless_until = None;
        self.queen = queen;
        self.note(MsgLevel::Notice, "A mated queen was introduced");
    }

    /// Read the colony's true state — the one place the simulation's ground
    /// truth is copied out for the player. Only an inspection may call this;
    /// everything else the player sees is projected from an older snapshot by
    /// [`Observation`].
    pub fn snapshot(&self, tick: u64) -> Snapshot {
        Snapshot {
            tick,
            population: self.population() as f32,
            food: self.counts.food() as f32,
            brood: (self.counts.eggs + self.counts.larvae + self.counts.capped) as f32,
            laying_room: self.counts.comb as f32,
            storage_room: None,
            crowding: None,
            thermal: None,
            queenright: !self.is_queenless(),
            pollen_short: self.pollen_short,
        }
    }

    pub fn inspection_snapshot(&self, tick: u64) -> Snapshot {
        let mut snapshot = self.snapshot(tick);
        snapshot.laying_room = self.frames[..self.queen_frame_limit()]
            .iter()
            .map(|f| f.count(Cell::is_comb))
            .sum::<usize>() as f32;
        snapshot.storage_room = Some((self.counts.comb + self.counts.bare) as f32);
        snapshot.thermal = Some(super::observation::ThermalObserved {
            brood_core: self.brood_temp,
            box_air: self.hive_temp,
            brood_present: snapshot.brood > 0.0,
        });
        snapshot.crowding = Some(super::observation::CrowdingObserved::inspect(
            &self.frames,
            self.queen_frame_limit(),
            self.queen_excluder,
        ));
        snapshot
    }

    /// Open the hive up and record what is inside. Costs the player working
    /// time, charged by the caller.
    pub fn inspect(&mut self, tick: u64) {
        let snap = self.inspection_snapshot(tick);
        self.obs.inspect(snap);
    }

    /// Frame indices that may be moved to a nucleus in a split: any deep frame
    /// (the nuc is a single deep box) that holds at least one drawn cell. Brood
    /// and the queen's own frame are eligible — moving the queen's frame carries
    /// only its comb and brood across; the queen herself is position state on
    /// the parent and stays behind, ending up on the now-bare frame.
    pub fn splittable_frames(&self) -> Vec<usize> {
        (0..self.frames.len())
            .filter(|&fi| {
                self.frames[fi].rows == FRAME_ROWS
                    && self.frames[fi].cells.iter().any(|c| !c.is_bare())
            })
            .collect()
    }

    /// Split this colony into a fresh queenless nucleus at `pos`: move half the
    /// adult bees and the chosen `take` frames (their drawn comb and stores are
    /// transferred, leaving bare foundation behind in the parent). The parent
    /// keeps the queen. `take` entries are validated against
    /// [`Hive::splittable_frames`]; up to a boxful (8) are honoured.
    pub fn split_into(&mut self, pos: (i32, i32), now: u64, take: &[usize]) -> Hive {
        let slots: Vec<Option<usize>> = take.iter().map(|&fi| Some(fi)).collect();
        self.split_into_slots(pos, now, &slots)
    }

    /// [`Hive::split_into`], with each parent frame hung in a chosen slot of
    /// the nucleus box: `slots[i]` is the parent frame that goes into nucleus
    /// slot `i`, or `None` to leave that slot as bare foundation. Lets the
    /// player arrange the nucleus the way a beekeeper would, brood in the
    /// middle and food to the sides. Ineligible or repeated frames are skipped.
    /// Shut the entrance for a move: every bee out foraging is shut out and
    /// lost, the rest are inside. Returns how many were lost.
    pub fn close_up(&mut self, now: u64) -> usize {
        let before = self.bees.len();
        self.bees.retain(|b| {
            !matches!(
                b.state,
                BeeState::Traveling { .. } | BeeState::Gathering { .. }
            )
        });
        for bee in &mut self.bees {
            bee.state = BeeState::InHive { until: now };
        }
        self.water = 0;
        before - self.bees.len()
    }

    /// Set the hive down at a new site and open it up. Everything the colony
    /// knew about the old landscape is no use here, and the foragers spend
    /// until `reorient_until` learning where home is.
    pub fn relocate(
        &mut self,
        pos: (i32, i32),
        water_source: Option<(i32, i32)>,
        now: u64,
        reorient_until: u64,
    ) {
        self.pos = pos;
        self.water_source = water_source;
        self.known_flowers.clear();
        self.flower_ads.clear();
        let center: Vec2 = pos.into();
        for bee in &mut self.bees {
            bee.pos = center;
            bee.state = BeeState::InHive { until: now };
            bee.news = None;
        }
        self.reset_interior_anim();
        self.bound_for = None;
        self.reorient_until = reorient_until;
    }

    pub fn split_into_slots(&mut self, pos: (i32, i32), now: u64, slots: &[Option<usize>]) -> Hive {
        let mut child = Hive::new_split(pos, now);
        // The nucleus rears its queen from the parent's eggs, so she is her
        // daughter, and starts laying when the queenless spell runs out.
        self.split_sequence += 1;
        let maturity = child.queenless_until.unwrap_or(now);
        // A persisted per-parent sequence also covers direct splits outside keeper jobs.
        let seed = self.queen.id
            ^ maturity.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ self.split_sequence.wrapping_mul(0xD1B5_4A32_D192_ED03);
        child.queen = self
            .queen
            .daughter_seeded(maturity, self.drones.traits, seed);
        child.drones = self.drones;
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

        // Move the physical frames, including identity and provenance, into their nucleus slots,
        // resetting the vacated parent slots to bare foundation.
        let eligible = self.splittable_frames();
        let mut taken = Vec::new();
        for (dest, fi) in slots.iter().enumerate() {
            let Some(fi) = *fi else { continue };
            if dest >= child.frames.len() || !eligible.contains(&fi) || taken.contains(&fi) {
                continue;
            }
            if child.frames[dest].rows != self.frames[fi].rows {
                continue;
            }
            let rows = self.frames[fi].rows;
            child.frames[dest] = std::mem::replace(&mut self.frames[fi], Frame::with_rows(rows));
            taken.push(fi);
        }
        // The nucleus raises its new queen on the brood it was given, so start
        // its (queenless) cluster on the most brood-filled frame.
        if let Some(fi) = (0..child.frames.len())
            .filter(|&fi| child.frames[fi].count(|c| c.is_brood()) > 0)
            .max_by_key(|&fi| child.frames[fi].count(|c| c.is_brood()))
        {
            child.queen_frame = fi;
            child.selected_frame = fi;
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
                self.log.push(LogEntry {
                    tick: self.now,
                    level,
                    text: text.clone(),
                });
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

    /// Give the starting colony a lived-in look: a rounded mass of drawn comb
    /// hanging from the top bars, worked solid in the middle of the box and
    /// petering out toward the walls, with stores and brood laid into it.
    fn seed(&mut self, rng: &mut impl Rng) {
        // Bees draw comb outward from the cluster, so the centre frames are
        // fully worked, the next ones out mostly so, and the outermost pair is
        // still bare foundation with room to grow into.
        let centre = (NUM_FRAMES - 1) as f32 / 2.0;
        for fi in 0..NUM_FRAMES {
            let off = (fi as f32 - centre).abs();
            if off > STARTER_DRAWN_FRAMES as f32 / 2.0 {
                continue;
            }
            let development = 1.0 - STARTER_COMB_FALLOFF * off;
            let rows = self.frames[fi].rows;
            let cx = FRAME_COLS as f32 / 2.0;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    let nx = (x as f32 + 0.5 - cx) / cx;
                    let ny = (y as f32 + 0.5) / rows as f32;
                    // Comb is attached along the top bar and worked downward
                    // and outward from there, so measure how far a cell is from
                    // that starting edge. Drawn comb is a solid sheet, not a
                    // scatter, so this picks the *extent* of the sheet: a
                    // part-worked frame carries a smaller patch hanging off the
                    // top bar rather than the same area speckled more thinly.
                    let d = ((nx * 0.85).powi(2) + (ny * 0.95).powi(2)).sqrt();
                    let reach = 1.0 - d / 1.28;
                    // Jitter the boundary so the sheet ends in a ragged margin
                    // instead of a drawn-on curve.
                    let ragged = rng.random::<f32>() * 0.14 - 0.07;
                    if reach + ragged > 1.0 - development {
                        self.frames[fi].set(x, y, Cell::Comb);
                    }
                }
            }
        }

        // Honey / nectar on the flank frames (heavier at the top).
        for &fi in &HONEY_FRAMES {
            let rows = self.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if self.frames[fi].get(x, y).is_comb() {
                        let r: f32 = rng.random();
                        if y < rows * 3 / 4 && r < 0.85 {
                            self.frames[fi].set(x, y, Cell::CappedHoney(CELL_UNITS));
                        } else if r < 0.35 {
                            self.frames[fi].set(x, y, Cell::Nectar(rng.random_range(2..=6) as f32));
                        }
                    }
                }
            }
        }

        // Pollen band.
        for &fi in &POLLEN_FRAMES {
            let rows = self.frames[fi].rows;
            for y in 0..rows {
                for x in 0..FRAME_COLS {
                    if self.frames[fi].get(x, y).is_comb() && rng.random::<f32>() < 0.5 {
                        self.seed_stored_pollen(fi, x, y, rng);
                    }
                }
            }
        }

        // Brood in the centre, ringed by a little pollen and arched over with
        // honey the way a working brood frame is.
        for &fi in &BROOD_FRAMES {
            self.paint_brood_frame(fi, STARTER_BROOD_RADIUS, rng);
        }
    }

    /// Lay a working brood frame into frame `fi`'s drawn comb: a ball of mixed
    /// eggs, larvae and capped brood `radius` cells across, ringed by pollen
    /// and arched over with honey, with a little nectar in the margins.
    fn paint_brood_frame(&mut self, fi: usize, radius: f32, rng: &mut impl Rng) {
        let rows = self.frames[fi].rows;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                if !self.frames[fi].get(x, y).is_comb() {
                    continue;
                }
                let dx = x as f32 - FRAME_COLS as f32 / 2.0;
                let dy = (y as f32 - rows as f32 / 2.0) * 2.0;
                let d = (dx * dx + dy * dy).sqrt();
                if d < radius {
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
                    // This comb did not appear this morning — a nucleus is
                    // sold on established brood frames that have already run
                    // several cycles, so the nest arrives the colour a worked
                    // nest should be rather than as fresh gold.
                    self.frames[fi].seed_cocoons(Frame::idx(x, y), rng.random_range(14..=26));
                } else if d < radius + 3.0 && rng.random::<f32>() < 0.6 {
                    self.seed_stored_pollen(fi, x, y, rng);
                } else if y < rows / 3 && rng.random::<f32>() < 0.75 {
                    // The honey arch across the top of the brood nest.
                    self.frames[fi].set(x, y, Cell::CappedHoney(CELL_UNITS));
                } else if rng.random::<f32>() < 0.3 {
                    self.frames[fi].set(x, y, Cell::Nectar(rng.random_range(2..=6) as f32));
                }
            }
        }
    }

    /// Lay a nucleus food frame into frame `fi`'s drawn comb: capped honey
    /// across the top, a band of pollen below it, and open comb at the bottom
    /// for the queen to spread her brood into.
    fn paint_food_frame(&mut self, fi: usize, rng: &mut impl Rng) {
        let rows = self.frames[fi].rows;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                if !self.frames[fi].get(x, y).is_comb() {
                    continue;
                }
                let r: f32 = rng.random();
                if y < rows * 2 / 5 && r < 0.85 {
                    self.frames[fi].set(x, y, Cell::CappedHoney(CELL_UNITS));
                } else if y < rows * 2 / 3 && r < 0.55 {
                    self.seed_stored_pollen(fi, x, y, rng);
                } else if r < 0.15 {
                    self.frames[fi].set(x, y, Cell::Nectar(rng.random_range(2..=6) as f32));
                }
            }
        }
    }

    /// A cell of stored pollen as it sits in comb that has been worked for a
    /// while: well packed, and mostly already cured into bee bread, with the
    /// odd raw cell where the foragers were still adding to the band. Used to
    /// paint the established comb a bought nucleus arrives on.
    /// Pack a cell of starting stores into frame `fi`, and file it under a
    /// plausible flower.
    ///
    /// Comb that arrives already worked was worked off flowers, so leaving it
    /// unattributed would strand it on the colourless fallback shade beside
    /// comb the player's own bees filled — two palettes on one frame.
    fn seed_stored_pollen(&mut self, fi: usize, x: usize, y: usize, rng: &mut impl Rng) {
        self.frames[fi].set(x, y, Self::stored_pollen_cell(rng));
        self.frames[fi].set_pollen(Frame::idx(x, y), Some(pollen::inherited(fi, x, y)));
    }

    fn stored_pollen_cell(rng: &mut impl Rng) -> Cell {
        let half = (POLLEN_CELL_UNITS * 0.5) as u32;
        let amt = rng.random_range(half..=POLLEN_CELL_UNITS as u32) as f32;
        if rng.random::<f32>() < 0.75 {
            Cell::BeeBread(amt)
        } else {
            Cell::Pollen(amt)
        }
    }

    pub fn recount(&mut self) {
        let mut c = CombCounts::default();
        for frame in &mut self.frames {
            // The frames' search index is derived from the same cells, so the
            // one function that re-reads every cell rebuilds both. This is
            // what makes `recount` the recovery point after a save is loaded
            // or a test writes `cells` directly.
            frame.rebuild_bits();
            for cell in &frame.cells {
                Self::tally(&mut c, *cell, true);
            }
        }
        self.counts = c;
    }

    /// Add or remove one cell's contribution to the running tallies.
    ///
    /// `recount` sums this over every cell; [`Hive::set_cell`] applies it twice
    /// (off for the old contents, on for the new) so the tallies stay exact
    /// without anything rescanning the comb. **A new cell kind needs an arm
    /// here**, or it will be counted as nothing at all.
    fn tally(c: &mut CombCounts, cell: Cell, add: bool) {
        // Subtraction saturates because a save written before a count existed
        // can start the hive off with a zero that a withdrawal would underflow.
        let bump = |n: &mut u32, by: u32| {
            *n = if add {
                n.saturating_add(by)
            } else {
                n.saturating_sub(by)
            };
        };
        match cell {
            Cell::Bare => bump(&mut c.bare, 1),
            Cell::Comb => bump(&mut c.comb, 1),
            Cell::Honey(a) | Cell::CappedHoney(a) => {
                bump(&mut c.honey, a.round() as u32);
                bump(&mut c.store_cells, 1);
            }
            Cell::Nectar(a) => {
                bump(&mut c.nectar, a.round() as u32);
                bump(&mut c.store_cells, 1);
            }
            Cell::Pollen(a) => {
                bump(&mut c.pollen, a.round() as u32);
                bump(&mut c.store_cells, 1);
            }
            Cell::BeeBread(a) => {
                let u = a.round() as u32;
                bump(&mut c.pollen, u);
                bump(&mut c.bread, u);
                bump(&mut c.store_cells, 1);
            }
            Cell::Syrup(a) => {
                bump(&mut c.syrup, a.round() as u32);
                bump(&mut c.store_cells, 1);
            }
            Cell::Egg { .. } => bump(&mut c.eggs, 1),
            Cell::Larva { .. } => bump(&mut c.larvae, 1),
            Cell::Capped { .. } => bump(&mut c.capped, 1),
        }
    }

    /// Put `cell` into cell `ci` of frame `fi`.
    ///
    /// **The single choke point for a colony changing its comb.** It keeps the
    /// frame's bit planes and the hive's [`CombCounts`] in step, which is what
    /// lets the economy skip a whole-comb `recount` every step. Anything that
    /// writes `frames[fi].cells[ci]` instead has to call [`Hive::recount`]
    /// afterwards or both will drift.
    fn set_cell(&mut self, fi: usize, ci: usize, cell: Cell) {
        self.set_cell_from(fi, ci, cell, Gain::Unknown);
    }

    /// [`Hive::set_cell`], saying where any nectar the write adds came from.
    fn set_cell_from(&mut self, fi: usize, ci: usize, cell: Cell, gain: Gain<'_>) {
        let old = self.frames[fi].cells[ci];
        Self::tally(&mut self.counts, old, false);
        Self::tally(&mut self.counts, cell, true);
        self.frames[fi].set_at_from(ci, cell, gain);
    }

    /// [`Hive::set_cell`] by `(x, y)`.
    fn set_cell_xy(&mut self, fi: usize, x: usize, y: usize, cell: Cell) {
        self.set_cell(fi, Frame::idx(x, y), cell);
    }

    /// Empty every brood cell in the nest, through [`Hive::set_cell`] so the
    /// tallies and the derived bit planes stay exact.
    #[cfg(test)]
    pub(crate) fn clear_brood_for_test(&mut self) {
        for fi in 0..self.frames.len() {
            for ci in 0..self.frames[fi].cells.len() {
                if matches!(
                    self.frames[fi].cells[ci],
                    Cell::Egg { .. } | Cell::Larva { .. } | Cell::Capped { .. }
                ) {
                    self.set_cell(fi, ci, Cell::Comb);
                }
            }
        }
    }

    /// Lay `n` sim cells of open brood into whatever comb will take it.
    #[cfg(test)]
    pub(crate) fn fill_open_brood_for_test(&mut self, n: u32) {
        let mut left = n;
        for fi in 0..self.frames.len() {
            for ci in 0..self.frames[fi].cells.len() {
                if left == 0 {
                    return;
                }
                if matches!(self.frames[fi].cells[ci], Cell::Comb) {
                    self.set_cell(fi, ci, Cell::Egg { age: 0 });
                    left -= 1;
                }
            }
        }
    }

    /// The tallies a fresh scan of the comb would produce.
    ///
    /// `recount` is kept as a **verifier** for the maintained counts (and as
    /// the rebuild point after a load), not as something the economy runs. The
    /// colony tests assert this matches `counts` after long runs of mutation.
    pub fn recounted(&self) -> CombCounts {
        let mut c = CombCounts::default();
        for frame in &self.frames {
            for cell in &frame.cells {
                Self::tally(&mut c, *cell, true);
            }
        }
        c
    }

    /// Do the maintained tallies still agree with the comb?
    pub fn counts_exact(&self) -> bool {
        let fresh = self.recounted();
        let c = self.counts;
        (
            fresh.bare,
            fresh.comb,
            fresh.honey,
            fresh.nectar,
            fresh.pollen,
        ) == (c.bare, c.comb, c.honey, c.nectar, c.pollen)
            && (fresh.bread, fresh.syrup, fresh.store_cells) == (c.bread, c.syrup, c.store_cells)
            && (fresh.eggs, fresh.larvae, fresh.capped) == (c.eggs, c.larvae, c.capped)
    }

    /// Capped honey on frame `fi`, in **units** — the sellable honey that frame
    /// holds. Uncapped nectar isn't sellable, so it's excluded.
    pub fn frame_honey(&self, fi: usize) -> u32 {
        self.frames.get(fi).map_or(0, |f| {
            f.cells
                .iter()
                .map(|c| if c.is_honey() { c.amount() } else { 0.0 })
                .sum::<f32>()
                .round() as u32
        })
    }

    /// Uncapped nectar on frame `fi`, in **units** — not sellable, and lost if
    /// the frame is harvested before it caps, so the panel can warn against
    /// harvesting a half-ripe frame.
    pub fn frame_nectar(&self, fi: usize) -> u32 {
        self.frames.get(fi).map_or(0, |f| {
            f.cells
                .iter()
                .map(|c| if c.is_nectar() { c.amount() } else { 0.0 })
                .sum::<f32>()
                .round() as u32
        })
    }

    /// What frame `fi`'s honey would sell as if harvested now.
    pub fn frame_variety(&self, fi: usize) -> crate::sim::Honey {
        self.frames.get(fi).map_or(crate::sim::Honey::Blend, |f| {
            crate::sim::Honey::grade(&f.honey_mix)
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
        let units = frame.convert_honey(to);
        if units > 0 {
            self.recount();
        }
        units
    }
    /// A **safety net, never a migration.** Make every frame's cell grid the
    /// size this build's box depths say it should be, so that loading a save
    /// whose shape is wrong (a frame moved between a deep and a shallow box,
    /// or a file from a build with other dimensions) can't panic on an
    /// out-of-range cell index.
    ///
    /// It does that by throwing the frame away: a mismatched frame is reset to
    /// bare comb of the right size, losing every cell of brood and stores on
    /// it. **Nothing may rely on this to change the comb scale.** The grid is
    /// converted on the way in by [`Hive::migrate_comb_scale`], driven by the
    /// grid the save records it was written on; by the time this runs there
    /// should be nothing left for it to find, which
    /// [`Hive::frames_are_the_right_shape`] asserts on the load path.
    ///
    /// Returns whether it had to fix anything.
    pub fn normalize_frames(&mut self) -> bool {
        self.sync_box_material();
        let mut changed = false;
        for f in &mut self.frames {
            let want = f.rows * FRAME_COLS;
            if f.cells.len() != want {
                f.id = 0;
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
        changed
    }

    /// Whether every frame is already the shape this build expects — the
    /// post-condition of a successful [`Hive::migrate_comb_scale`], and the
    /// thing [`Hive::normalize_frames`] would otherwise paper over.
    pub fn frames_are_the_right_shape(&self) -> bool {
        self.frames
            .iter()
            .all(|f| f.cells.len() == f.rows * FRAME_COLS)
    }

    /// Put a colony saved on another comb grid onto this one.
    ///
    /// The comb scale is the one abstraction in the model that is free to
    /// change between builds (L1 → L2 → L3): the frame stays a Langstroth
    /// frame, but how finely the simulation chops it up does not. A save
    /// records the grid it was written on, so when that differs from
    /// [`FRAME_COLS`] × [`FRAME_ROWS`] every frame in it has to be resampled
    /// rather than discarded.
    ///
    /// What is preserved, and why:
    ///
    /// * **The picture.** Cells are resampled nearest-neighbour, so a brood
    ///   nest stays one contiguous ball and a honey arch stays an arch. Any
    ///   scheme that interleaved or redistributed cells would hand the player
    ///   back a checkerboard.
    /// * **Mass, not counts.** A unit of stores is worth `0.83 / S` grams, so
    ///   subdividing a cell into `k` finer cells that each hold what it held
    ///   multiplies the unit count by `k` and leaves the *grams* alone. That
    ///   falls out of the resampling for free and is what the round-trip test
    ///   asserts.
    /// * **Ages in ticks.** A brood stage is a duration and durations do not
    ///   scale, so ages are copied across untouched.
    /// * **Bee counts.** The agent scale ([`REAL_BEES_PER_AGENT`]) is separate
    ///   from the comb scale, so the bee list is left exactly as it was; only
    ///   what the bees are *carrying* — which is counted in units — is
    ///   converted.
    ///
    /// Going the other way (a finer save onto a coarser grid) merges cells by
    /// dropping the ones that have no representative, which keeps the picture
    /// and the mass right on average but is not exact. It exists so that a
    /// save from a later build is not simply destroyed.
    pub fn migrate_comb_scale(&mut self, old_cols: usize, old_deep_rows: usize) {
        if old_cols == 0 || old_deep_rows == 0 {
            return;
        }
        if old_cols == FRAME_COLS && old_deep_rows == FRAME_ROWS {
            return;
        }
        // Shallow frames are half a deep one at every scale, so a save's
        // shallow row count follows from its deep one.
        let old_shallow_rows = (old_deep_rows / 2).max(1);
        for f in &mut self.frames {
            let old_rows = if f.rows == old_shallow_rows && old_shallow_rows != old_deep_rows {
                old_shallow_rows
            } else {
                old_deep_rows
            };
            let new_rows = if old_rows == old_deep_rows {
                FRAME_ROWS
            } else {
                FRAME_ROWS_SHALLOW
            };
            f.resample(old_cols, old_rows, new_rows);
        }
        // Units in flight and units remembered are units like any other.
        let unit_ratio = (FRAME_COLS * FRAME_ROWS) as f32 / (old_cols * old_deep_rows) as f32;
        for b in &mut self.bees {
            b.carry *= unit_ratio;
        }
        for m in &mut self.known_flowers {
            m.nectar *= unit_ratio;
            m.pollen *= unit_ratio;
        }
        // Part-paid rations: each is a fraction of a unit owed, so each is a
        // smaller fraction of a smaller unit on a finer grid.
        for debt in [
            &mut self.lay_debt,
            &mut self.feed_debt,
            &mut self.build_debt,
            &mut self.build_food,
            &mut self.nurse_pollen_debt,
            &mut self.nurse_food_debt,
            &mut self.starve_debt,
            &mut self.adult_pollen_debt,
        ] {
            *debt *= unit_ratio;
        }
        // The queen stands where she stood, in the new grid's coordinates.
        self.queen_cell = (
            (self.queen_cell.0 * FRAME_COLS / old_cols).min(FRAME_COLS - 1),
            (self.queen_cell.1 * FRAME_ROWS / old_deep_rows).min(FRAME_ROWS - 1),
        );
        self.recount();
        self.reset_interior_anim();
    }

    /// Put a pre-S2 colony onto the real time scale.
    ///
    /// Before S2 a worker spent 1,800 / 3,200 / 5,000 ticks as egg, larva and
    /// pupa — 5 game-days, i.e. 38 real days — and an adult lived 22,000–40,000
    /// ticks, with autumn bees given 3.5× that. None of those numbers mean the
    /// same thing now, and a saved colony is full of them. Two conversions put
    /// it right, and neither may move the colony:
    ///
    /// - **Brood** keeps its *position within its stage*. A larva two-thirds of
    ///   the way through its old stage is a larva two-thirds of the way through
    ///   the new one, so nothing hatches early, nothing is stranded, and the
    ///   nest the player left is the nest they come back to.
    /// - **Adults** keep their *position within their life*. Giving a bee her
    ///   new span measured from her old birthday would kill most of the colony
    ///   on the spot — the old spans are longer than the new ones — so instead
    ///   her birthday is moved to wherever it has to be for her to be the same
    ///   fraction through a new-scale life. A colony of mixed ages stays a
    ///   colony of mixed ages, and the first deaths come when they would have.
    ///
    /// The bees' new spans are read off their old ones rather than drawn fresh,
    /// so a colony that was all young bees stays all young bees and the load
    /// needs no RNG.
    ///
    /// Writing `cells` directly here leaves the derived bit planes stale; the
    /// caller (`App::apply_snapshot`) calls `recount`, which rebuilds them.
    /// Nothing changes a cell's *kind*, so the tallies are untouched either
    /// way.
    pub fn migrate_life_cycle(&mut self, now: u64) {
        /// The brood stage lengths this save's ages were written against.
        const OLD_EGG: u32 = 1_800;
        const OLD_LARVA: u32 = 3_200;
        const OLD_CAPPED: u32 = 5_000;
        /// The adult lifespan band they were drawn from, and the threshold
        /// above which one had been given the old 3.5× winter-bee multiplier.
        const OLD_LIFE_MIN: f32 = 22_000.0;
        const OLD_LIFE_MAX: f32 = 40_000.0;
        const OLD_WINTER_MARK: u64 = 60_000;

        let restage = |age: u32, old: u32, new: u32| -> u32 {
            let frac = (age as f32 / old as f32).clamp(0.0, 1.0);
            ((frac * new as f32) as u32).min(new.saturating_sub(1))
        };
        for f in &mut self.frames {
            for cell in f.cells.iter_mut() {
                *cell = match *cell {
                    Cell::Egg { age } => Cell::Egg {
                        age: restage(age, OLD_EGG, EGG_TICKS),
                    },
                    Cell::Larva { age } => Cell::Larva {
                        age: restage(age, OLD_LARVA, LARVA_TICKS),
                    },
                    Cell::Capped { age } => Cell::Capped {
                        age: restage(age, OLD_CAPPED, CAPPED_TICKS),
                    },
                    other => other,
                };
            }
        }

        for b in &mut self.bees {
            let old_life = b.dies.saturating_sub(b.born).max(1) as f32;
            let winter = b.dies.saturating_sub(b.born) > OLD_WINTER_MARK;
            // Where she sat in the old band, so a bee that had been given a
            // long life still gets one.
            let base = if winter {
                (old_life / WINTER_BEE_LIFESPAN_MULT_LEGACY - OLD_LIFE_MIN)
                    / (OLD_LIFE_MAX - OLD_LIFE_MIN)
            } else {
                (old_life - OLD_LIFE_MIN) / (OLD_LIFE_MAX - OLD_LIFE_MIN)
            }
            .clamp(0.0, 1.0);
            let (lo, hi) = if winter {
                (WINTER_LIFE_MIN_DAYS, WINTER_LIFE_MAX_DAYS)
            } else {
                (SUMMER_LIFE_MIN_DAYS, SUMMER_LIFE_MAX_DAYS)
            };
            let new_life = real_days(lo + base * (hi - lo)).max(1);
            let lived = (now.saturating_sub(b.born) as f32 / old_life).clamp(0.0, 1.0);
            let into = (lived * new_life as f32) as u64;
            b.born = now.saturating_sub(into);
            b.dies = b.born + new_life;
            b.winter = winter;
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

    /// How many of the colony's bees are on the wing *outbound*, and how many
    /// are on their way *home*.
    ///
    /// The yard view needs this to decide which way its ambient traffic should
    /// be flying. The two numbers are nothing like equal over a day: the
    /// morning is almost all departures and the last hour before dark is almost
    /// all arrivals, because a forager who leaves too late never gets back.
    /// Drawing a fixed out-and-back loop regardless, as the yard used to, shows
    /// a stream of bees leaving at dusk — exactly when the real colony has
    /// stopped sending any out.
    ///
    /// Bees gathering on a blossom are deliberately counted in neither: they
    /// are parked at the far end of the trip and are not traffic at all.
    pub fn bees_in_flight(&self) -> (usize, usize) {
        let mut out = 0;
        let mut home = 0;
        for b in &self.bees {
            if let BeeState::Traveling { purpose, .. } = b.state {
                match purpose {
                    Purpose::ToHive => home += 1,
                    Purpose::ToFlower { .. } | Purpose::ToWater { .. } | Purpose::Scout => out += 1,
                }
            }
        }
        (out, home)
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

    /// Close off the day's measurements: the running tallies become
    /// [`Hive::prev_day`] and a fresh day starts. Called once per game-day from
    /// `App::record_day`. Measurement only — it touches nothing the simulation
    /// reads.
    pub fn roll_day(&mut self) {
        self.prev_day = std::mem::take(&mut self.day);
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

    /// How hard the colony lets its queen lay, `0..=1`, from the stores it has
    /// to raise the brood on.
    ///
    /// A real colony rations brood to what it can feed: in a dearth the nurses
    /// feed the queen less and eat back eggs and young larvae rather than raise
    /// brood they will starve. Without that a crowded yard booms on the spring
    /// flow, outruns its forage, then loses its brood to pollen famine and goes
    /// into autumn with no young bees to replace the old. Pollen is judged
    /// against `POLLEN_TARGET_DAYS` of the current draw, so the nest grows to
    /// what the pollen income will carry and no further; honey shuts laying
    /// down only as stores fall toward a couple of days' burn.
    /// Returns the pollen and honey factors separately; laying follows the
    /// smaller.
    fn brood_appetite(&self) -> (f32, f32) {
        (self.pollen_drive(), self.food_drive())
    }

    /// The pollen factor **P** of the laying rate, `0..=1`.
    ///
    /// Supply is what is in the combs *plus* what is coming in the door
    /// ([`POLLEN_FRESH_WEIGHT`]), both measured against the colony's own daily
    /// protein draw, and the response saturates rather than growing without
    /// bound: a colony with twice the pollen it needs does not lay twice as
    /// hard, it simply isn't short. With neither stores nor income this is
    /// exactly zero and the queen stops, which is what a pollen dearth does to
    /// a real brood nest.
    fn pollen_drive(&self) -> f32 {
        let s = (self.pollen_fill() + POLLEN_FRESH_WEIGHT * self.pollen_income_fill()).max(0.0);
        s / (s + POLLEN_DRIVE_HALF)
    }

    /// Recent pollen income, on the same scale [`Hive::pollen_fill`] uses: a
    /// multiple of `POLLEN_TARGET_DAYS` of the colony's daily pollen draw.
    ///
    /// [`Hive::pollen_fresh`] holds the units stored over the last
    /// [`POLLEN_FRESH_DAYS`] (exponentially weighted), so dividing it by that
    /// window gives units per real day.
    fn pollen_income_fill(&self) -> f32 {
        let larvae = self.counts.larvae as f32;
        let pop = self.bees.len() as f32;
        let daily =
            (larvae * NURSE_POLLEN_PER_LARVA_DAY + pop * ADULT_POLLEN_PER_BEE_DAY).max(1e-3);
        // The draw is per *game*-day; the income window is in real days.
        let per_game_day = self.pollen_fresh / POLLEN_FRESH_DAYS * REAL_DAYS_PER_GAME_DAY;
        per_game_day / (daily * POLLEN_TARGET_DAYS).max(1.0)
    }

    /// The food factor **F** of the laying rate, `0..=1`: honey and nectar in
    /// the comb against the colony's target buffer, shutting laying down as the
    /// stores fall toward [`BROOD_FOOD_FLOOR`].
    fn food_drive(&self) -> f32 {
        ((self.food_fill() - BROOD_FOOD_FLOOR) / (1.0 - BROOD_FOOD_FLOOR)).clamp(0.0, 1.0)
    }

    /// The nurse-capacity factor **N** of the laying rate, `0..=1`.
    ///
    /// However willing the queen and however good the flow, a colony can only
    /// feed as much open brood as it has bees able to feed it. This is the one
    /// factor in the laying rate that scales with the colony, and so the one
    /// that makes a nucleus build up at a nucleus's pace instead of its
    /// queen's. The taper over the last [`NURSE_SOFT_FRAC`] of the cap keeps
    /// the brood nest from oscillating against a hard edge.
    ///
    /// The denominator is the nursing-capable *population*
    /// ([`Hive::nurse_bees`]), not a count of who happens to be indoors at
    /// this instant. It used to be the latter, which was wrong twice over: a
    /// queen does not stop laying because the foragers are out on a warm
    /// afternoon, and because the count swung with the weather the cap was
    /// never actually enforced — a two-year run reached 7.1 open cells per
    /// bee at home against a nominal ceiling of 2.
    fn nurse_drive(&self, clock: &Clock) -> f32 {
        let cap = OPEN_BROOD_PER_NURSE * self.nurse_bees(clock) * REAL_BEES_PER_AGENT
            / REAL_CELLS_PER_SIM_CELL;
        if cap <= 0.0 {
            return 0.0;
        }
        let open = self.open_brood() as f32;
        ((cap - open) / (NURSE_SOFT_FRAC * cap)).clamp(0.0, 1.0)
    }

    /// The bees physiologically able to feed larvae, in agents.
    ///
    /// Two kinds qualify. A summer worker nurses in the window her brood-food
    /// glands are up, [`NURSE_AGE_FIRST_DAYS`] to [`NURSE_AGE_LAST_DAYS`] of
    /// adult life (Winston 1987 ch. 6) — about 30% of a summer colony, since
    /// that is nine days of a thirty-day life. A *diutinus* winter bee
    /// qualifies whatever her age: carrying the vitellogenin to rear the first
    /// spring brood is what she is for (Amdam & Omholt 2002). But her glands
    /// are regressed while the colony is shut down and take a lengthening day
    /// to bring back up, so she counts only once the seasonal drive has come
    /// back past [`LAY_SEASON_DRIVE`] — the exact mirror of the cue that cast
    /// her as a winter bee in the first place, and keyed off the sun rather
    /// than off the brood she is being asked to permit, which would be
    /// circular. Midwinter, when the days are shortest and a Tasmanian
    /// nucleus should be broodless, is on the wrong side of that line.
    fn nurse_bees(&self, clock: &Clock) -> f32 {
        let reactivated = laying_drive(clock) >= LAY_SEASON_DRIVE;
        let now = self.now;
        self.bees
            .iter()
            .filter(|b| {
                if b.winter {
                    reactivated
                } else {
                    let age = ticks_to_real_days(now.saturating_sub(b.born));
                    (NURSE_AGE_FIRST_DAYS..NURSE_AGE_LAST_DAYS).contains(&age)
                }
            })
            .count() as f32
    }

    /// Open brood — eggs and larvae — the cells that have to be fed. Capped
    /// brood needs warmth but no nursing.
    pub fn open_brood(&self) -> u32 {
        self.counts.eggs + self.counts.larvae
    }

    /// Real open-brood cells per real adult bee: the cue the colony reads to
    /// decide whether the bees it is rearing now are summer bees or winter
    /// ones, and whether its overwintered bees are back at work.
    fn open_brood_per_bee(&self) -> f32 {
        let bees = self.bees.len() as f32 * REAL_BEES_PER_AGENT;
        if bees <= 0.0 {
            return 0.0;
        }
        self.open_brood() as f32 * REAL_CELLS_PER_SIM_CELL / bees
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
    /// doesn't jump between frames. `tick` may be fractional (the whole tick
    /// plus the renderer's sub-tick) so the progress advances smoothly between
    /// simulation ticks. Only bees within the last `SCENE_TRANSIT_TICKS` of
    /// their trip are included.
    pub fn bees_arriving(&self, tile: (i32, i32), tick: f64) -> Vec<(f32, u64)> {
        let mut out = Vec::new();
        for b in &self.bees {
            if let BeeState::Traveling {
                depart,
                arrive,
                purpose,
                ..
            } = b.state
            {
                // The final approach to either a blossom or a watering spot on
                // this tile (water carriers land here just like nectar foragers).
                let dest = match purpose {
                    Purpose::ToFlower { tile: t, .. } | Purpose::ToWater { tile: t } => Some(t),
                    _ => None,
                };
                if dest != Some(tile) {
                    continue;
                }
                let window = SCENE_TRANSIT_TICKS.min(arrive.saturating_sub(depart).max(1)) as f64;
                let remaining = (arrive as f64 - tick).max(0.0);
                if remaining <= window {
                    let s = 1.0 - remaining / window;
                    out.push((s.clamp(0.0, 1.0) as f32, b.born ^ (b.dies << 1)));
                }
            }
        }
        out
    }

    /// Cosmetic companion to `bees_arriving`: foragers that have just lifted off
    /// `tile`, as `(s, seed)` with `s` climbing from 0 (leaving a flower) to 1
    /// (gone off-scene). This covers *every* way a bee leaves the tile — heading
    /// home with a load, or hopping straight to a neighbouring patch when this
    /// blossom runs dry — so a bee always climbs out of the scene instead of
    /// blinking away. `tick` may be fractional for smooth motion. Only bees
    /// within the first `SCENE_TRANSIT_TICKS` after departure are included.
    pub fn bees_departing(&self, tile: (i32, i32), tick: f64) -> Vec<(f32, u64)> {
        let origin = Vec2::from(tile);
        let mut out = Vec::new();
        for b in &self.bees {
            if let BeeState::Traveling {
                from,
                to,
                depart,
                arrive,
                ..
            } = b.state
            {
                // Only bees whose leg *starts* on this tile and heads elsewhere
                // are leaving it; a leg arriving here (to ≈ origin) is handled by
                // `bees_arriving`.
                if from.dist(origin) > 0.75 || to.dist(origin) <= 0.75 {
                    continue;
                }
                let window = SCENE_TRANSIT_TICKS.min(arrive.saturating_sub(depart).max(1)) as f64;
                let elapsed = (tick - depart as f64).max(0.0);
                if elapsed <= window {
                    let s = elapsed / window;
                    out.push((s.clamp(0.0, 1.0) as f32, b.born ^ (b.dies << 1)));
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

    /// Cosmetic helper for the GUI forage scene: every forager on its way to
    /// `tile` (for nectar, pollen or water), as `(ticks_left, seed)` with the
    /// same seed as `bees_resting`. Unlike `bees_arriving` this isn't limited to
    /// the end of the trip, so the scene can time its own landing animation
    /// against when the bee will really arrive. `tick` may be fractional.
    pub fn bees_inbound(&self, tile: (i32, i32), tick: f64) -> Vec<(f64, u64)> {
        self.bees
            .iter()
            .filter_map(|b| match b.state {
                BeeState::Traveling {
                    arrive,
                    purpose: Purpose::ToFlower { tile: t, .. } | Purpose::ToWater { tile: t },
                    ..
                } if t == tile => Some(((arrive as f64 - tick).max(0.0), b.born ^ (b.dies << 1))),
                _ => None,
            })
            .collect()
    }

    /// Cosmetic helper for the forage scene: how full the pollen baskets are
    /// (0..1 of a full load) for every pollen-carrying bee working, landing on
    /// or leaving `tile`, keyed by the same seed as `bees_resting`. Lets the view
    /// draw loads swelling as a forager works and heading home packed.
    ///
    /// Each load also carries the tile it was packed on, so the view can colour
    /// the baskets after the flower that was worked — a forager is flower
    /// constant within a trip, and her load comes home wattle-lemon or
    /// clover-brown accordingly. It is the same answer the colony files a load
    /// under when it reaches the comb (see `Purpose::ToHive`): the patch she
    /// last had her head in, which is not always the tile being watched once
    /// she has hopped on to a neighbour.
    pub fn pollen_loads(&self, tile: (i32, i32)) -> Vec<PollenLoad> {
        let here = Vec2::from(tile);
        self.bees
            .iter()
            .filter(|b| b.carry_kind == Resource::Pollen && b.carry > 0.0)
            .filter(|b| match b.state {
                BeeState::Gathering { tile: t, .. } => t == tile,
                BeeState::Traveling { from, to, .. } => {
                    from.dist(here) <= 0.75 || to.dist(here) <= 0.75
                }
                _ => false,
            })
            .map(|b| {
                let worked = b.news.as_ref().map(|n| n.tile).or(match b.state {
                    BeeState::Gathering { tile: t, .. } => Some(t),
                    _ => None,
                });
                (
                    b.born ^ (b.dies << 1),
                    (b.carry / CARRY_CAPACITY).clamp(0.0, 1.0),
                    worked,
                )
            })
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
    /// How full the boxes are with bees, against what they hold: the colony
    /// is crowded enough to swarm at [`SWARM_CROWD_FRAC`].
    pub fn crowding(&self) -> f32 {
        let per_box = MAX_POP as f32 / MAX_BOXES as f32;
        self.bees.len() as f32 / (self.boxes() as f32 * per_box).max(1.0)
    }

    fn can_swarm(&self, tick: u64, season: Season) -> bool {
        if !matches!(season, Season::Spring | Season::Summer) {
            return false;
        }
        if tick.saturating_sub(self.last_swarm) < SWARM_COOLDOWN {
            return false;
        }
        let per_box = MAX_POP as f32 / MAX_BOXES as f32;
        let crowded = self.bees.len() as f32 >= self.boxes() as f32 * per_box * SWARM_CROWD_FRAC;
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

    /// Whether the colony has died out: no bees left, and no brood on the way
    /// to replace them.
    ///
    /// A colony is only ever *lost*, never emptied and left running — a hive
    /// with no bees cannot warm brood, fetch food or defend itself, so once the
    /// last of them is gone there is no path back. Without this a starved-out
    /// colony sat in the yard indefinitely with a queen laying into an empty
    /// box, and a winter that ought to have cost the player a hive cost them
    /// nothing at all.
    pub fn is_dead(&self) -> bool {
        self.bees.is_empty()
            && self.counts.eggs == 0
            && self.counts.larvae == 0
            && self.counts.capped == 0
    }

    /// The woodenware this hive is built from, as `(deep, material)` pairs plus
    /// its lid and floor — what the beekeeper gets back when a colony dies. The
    /// bees are lost; the boxes, lid and floor are not, and neither is the drawn
    /// comb in them, which is why a deadout is so much quicker to restock than a
    /// bare box is to draw out.
    pub fn woodenware(&self) -> (Vec<(bool, Material)>, Material, Material) {
        let boxes = (0..self.boxes())
            .map(|i| (self.box_kind(i) == BoxKind::Deep, self.box_material(i)))
            .collect();
        (boxes, self.lid, self.floor)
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
        if !self.obs.probes.is_empty() {
            self.obs.probes.resize_with(n, || None);
        }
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
        let kind = if deep {
            BoxKind::Deep
        } else {
            BoxKind::Shallow
        };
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
        if !self.obs.probes.is_empty() {
            self.obs.probes.push(None);
        }
        self.recount();
        let depth = if kind == BoxKind::Shallow {
            "shallow"
        } else {
            "deep"
        };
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

    /// Lift box `bi` off the stack, with its frames and its timber.
    ///
    /// The brood box can't be lifted: it sits on the floor, over the entrance,
    /// and the colony is in it. Boxes above the one taken drop down to close
    /// the gap, exactly as they do when a beekeeper restacks a hive.
    pub fn lift_box(&mut self, bi: usize) -> Option<LiftedBox> {
        if bi == 0 || bi >= self.boxes() {
            return None;
        }
        let start = bi * FRAMES_PER_BOX;
        let end = (start + FRAMES_PER_BOX).min(self.frames.len());
        let queen_slot = (start..end)
            .contains(&self.queen_frame)
            .then(|| self.queen_frame - start);
        let frames: Vec<Frame> = self.frames.drain(start..end).collect();
        let probe = if bi < self.obs.probes.len() {
            self.obs.probes.remove(bi)
        } else {
            None
        };
        let material = if bi < self.box_material.len() {
            self.box_material.remove(bi)
        } else {
            Material::default()
        };
        // Frames above the gap have all shuffled down a box.
        if queen_slot.is_none() && self.queen_frame >= end {
            self.queen_frame -= frames.len();
        }
        if self.selected_frame >= end {
            self.selected_frame -= frames.len();
        }
        self.settle_stack();
        Some(LiftedBox {
            frames,
            material,
            probe,
            queen_slot,
        })
    }

    /// Set a lifted box down on this hive at position `at` (1 = straight on top
    /// of the brood box, `boxes()` = on the very top), pushing anything already
    /// at that height up the stack. Refused if the hive is already as tall as it
    /// is allowed to get. Nothing may go under the brood box, so `at` is
    /// clamped above it.
    pub fn set_box_down(&mut self, at: usize, box_: LiftedBox) -> bool {
        if self.boxes() >= MAX_BOXES {
            self.note(MsgLevel::Info, "Already at the maximum hive height");
            return false;
        }
        let at = at.clamp(1, self.boxes());
        if box_.probe.is_some() || !self.obs.probes.is_empty() {
            self.obs.probes.resize_with(self.boxes(), || None);
            self.obs.probes.insert(at, box_.probe);
        }
        let start = (at * FRAMES_PER_BOX).min(self.frames.len());
        let n = box_.frames.len();
        let tail: Vec<Frame> = self.frames.drain(start..).collect();
        self.frames.extend(box_.frames);
        self.frames.extend(tail);
        self.box_material
            .insert(at.min(self.box_material.len()), box_.material);
        if let Some(slot) = box_.queen_slot {
            // She came up with this box, so she goes back down in it.
            self.queen_frame = start + slot;
        } else if self.queen_frame >= start {
            self.queen_frame += n;
        }
        if self.selected_frame >= start {
            self.selected_frame += n;
        }
        self.settle_stack();
        true
    }

    /// Put the hive back in order after boxes have been added, taken away or
    /// restacked: nothing may be left pointing at a frame that has moved or
    /// gone, the excluder can only sit in a seam that still exists, and the
    /// interior view's crowd is stale the moment the frames under it change.
    fn settle_stack(&mut self) {
        self.sync_box_material();
        let last = self.frames.len().saturating_sub(1);
        self.selected_frame = self.selected_frame.min(last);
        self.queen_frame = self.queen_frame.min(last);
        if let Some(f) = self.frames.get(self.queen_frame) {
            self.queen_cell = (
                self.queen_cell.0.min(FRAME_COLS - 1),
                self.queen_cell.1.min(f.rows.saturating_sub(1)),
            );
        }
        if let Some(p) = self.queen_excluder
            && p + 1 >= self.boxes()
        {
            self.queen_excluder = None;
        }
        self.recount();
        self.reset_interior_anim();
    }

    /// Remove the top box. Only allowed when it is the topmost super (never the
    /// brood box) and it holds no brood or stores, so nothing is thrown away.
    pub fn remove_box(&mut self) -> bool {
        if self.boxes() <= 1 {
            self.note(MsgLevel::Info, "Can't remove the brood box");
            return false;
        }
        let start = self.frames.len() - FRAMES_PER_BOX;
        let occupied = self.frames[start..]
            .iter()
            .any(|f| f.count(|c| c.is_brood() || c.is_store()) > 0);
        if occupied {
            self.note(MsgLevel::Info, "Top box still has brood or stores");
            return false;
        }
        self.frames.truncate(start);
        self.box_material.pop();
        self.obs.probes.pop();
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
        if let Some(p) = self.queen_excluder
            && p + 1 >= self.boxes()
        {
            self.queen_excluder = None;
        }
        self.recount();
        self.note(
            MsgLevel::Notice,
            format!(
                "Removed the top box \u{2014} hive is now {} high",
                self.boxes()
            ),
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

    /// [`Hive::nest_dist`] by cell index.
    fn nest_dist_ci(&self, fi: usize, ci: usize) -> f32 {
        self.nest_dist(fi, ci % FRAME_COLS, ci / FRAME_COLS)
    }

    /// The brood ball's outer radius: the greatest `nest_dist` of any brood
    /// cell. Pollen is stored just beyond this so it wraps the ball as a band
    /// rather than invading the central cells the queen needs to lay in.
    fn brood_radius(&self) -> f32 {
        let mut r = 0.0f32;
        for fi in 0..self.frames.len() {
            // `nest_dist` rises with a frame's centre-outward ranking, so the
            // furthest brood cell on a frame is the last one in that ranking —
            // one backward word scan per frame instead of every cell.
            let bits = &self.frames[fi].bits;
            let Some(order) = bits.order() else { continue };
            if let Some(p) = bits.last_rank(&BROOD_PLANES) {
                r = r.max(self.nest_dist_ci(fi, order.cells[p] as usize));
            }
        }
        r
    }

    /// Nearest empty drawn-comb cell in `fi` to a point, if any.
    fn nearest_comb(&self, fi: usize, near: (f32, f32)) -> Option<(usize, usize)> {
        self.nearest_cell(fi, near, Cell::is_comb)
    }

    /// The drawn cell nearest `near` on frame `fi` that satisfies `want`.
    pub(crate) fn nearest_cell(
        &self,
        fi: usize,
        near: (f32, f32),
        want: impl Fn(Cell) -> bool,
    ) -> Option<(usize, usize)> {
        let rows = self.frames[fi].rows;
        let mut best: Option<((usize, usize), f32)> = None;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                if want(self.frames[fi].get(x, y)) {
                    let dx = x as f32 - near.0;
                    let dy = y as f32 - near.1;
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
    /// Kept as the one-unit reference form the batched version must match,
    /// and exercised as such by the equivalence tests.
    #[cfg(test)]
    fn store_unit(&mut self, kind: Resource, from: Option<pollen::Source>) -> bool {
        match kind {
            Resource::Pollen => self.store_pollen_unit(self.brood_radius(), from),
            _ => self.store_food_unit(),
        }
    }

    /// Drop one unit of `kind` (nectar or pollen) into cell `(fi, x, y)`, which
    /// must be empty comb or a not-yet-full store cell of that same kind: tops
    /// the cell up toward `CELL_UNITS`, opening fresh comb into a one-unit cell
    /// when it started empty. Keeps the tallies in step.
    /// Kept as the one-unit reference form the batched version must match,
    /// and exercised as such by the equivalence tests.
    #[cfg(test)]
    fn deposit_cell(
        &mut self,
        fi: usize,
        x: usize,
        y: usize,
        kind: Resource,
        from: Option<pollen::Source>,
    ) {
        self.fill_cell(fi, Frame::idx(x, y), kind, from, 1);
    }

    /// As [`Hive::deposit_cell`], but putting up to `want` units in at once,
    /// returning how many fitted.
    ///
    /// Identical to calling `deposit_cell` `want` times: the cell fills one
    /// unit at a time up to its cap either way, and the cap, the pollen
    /// colouring rule (fresh comb takes the load's colour, a part-full cell
    /// keeps what it had) and the tallies all land in the same place. Doing it
    /// in one visit is what stops a whole delivery of nectar re-searching the
    /// comb once per unit.
    fn fill_cell(
        &mut self,
        fi: usize,
        ci: usize,
        kind: Resource,
        from: Option<pollen::Source>,
        want: u32,
    ) -> u32 {
        let gain = from.map_or(Gain::Unknown, Gain::From);
        self.fill_cell_from(fi, ci, kind, from, gain, want)
    }

    /// [`Hive::fill_cell`], saying where nectar put in came from when that is
    /// not simply `from` (nectar moved between frames carries its own mix).
    fn fill_cell_from(
        &mut self,
        fi: usize,
        ci: usize,
        kind: Resource,
        from: Option<pollen::Source>,
        gain: Gain<'_>,
        want: u32,
    ) -> u32 {
        let c = self.frames[fi].cells[ci];
        // Pollen packs denser than an open store, so its cells hold more units
        // before they are full — a load tops one up, it does not finish it.
        let cap = match kind {
            Resource::Pollen => POLLEN_CELL_UNITS,
            _ => CELL_UNITS,
        };
        // How many single-unit deposits the cell has room for. Each adds one
        // unit, clamped at the cap, so a cell holding 5.5 of 6 takes exactly
        // one more — the top-up is a whole bee-load either way.
        let room = (cap - c.amount()).max(0.0).ceil() as u32;
        let placed = want.min(room);
        if placed == 0 {
            return 0;
        }
        let amt = (c.amount() + placed as f32).min(cap);
        match kind {
            Resource::Pollen => {
                // Fresh comb takes the colour of whatever is being packed into
                // it; a cell already part full keeps what it had, because the
                // load is rammed down on top of what is in there and the cell
                // reads as whatever most of it is.
                if c.is_comb() && from.is_some() {
                    self.frames[fi].set_pollen(ci, from);
                }
                if from.is_some() {
                    self.last_pollen = from;
                }
                self.set_cell(fi, ci, Cell::Pollen(amt));
            }
            _ => self.set_cell_from(fi, ci, Cell::Nectar(amt), gain),
        }
        placed
    }

    /// Draw one unit out of the store cell `(fi, x, y)`, emptying it back to
    /// drawn comb when the last unit leaves. Keeps the tallies in step.
    /// Kept as the one-unit reference form the batched version must match,
    /// and exercised as such by the equivalence tests.
    #[cfg(test)]
    fn withdraw_cell(&mut self, fi: usize, x: usize, y: usize) {
        self.drain_cell(fi, Frame::idx(x, y), 1);
    }

    /// As [`Hive::withdraw_cell`], but drawing up to `want` units out at once,
    /// returning how many came out.
    ///
    /// Identical to calling `withdraw_cell` `want` times: a sealed cell opens
    /// on the first unit and stays open, a cell that runs dry goes back to
    /// drawn comb and loses its pollen colour, and the tallies move by the
    /// units actually taken.
    fn drain_cell(&mut self, fi: usize, ci: usize, want: u32) -> u32 {
        let c = self.frames[fi].cells[ci];
        if !c.is_store() {
            return 0;
        }
        // How many single-unit withdrawals this cell has in it. Each takes one
        // unit off and empties the cell the moment half a unit or less would
        // be left, so a cell holding 5.5 units yields five, not six — the
        // last half unit is lost with the cell, exactly as it was before.
        let avail = ((c.amount() - 0.5).ceil() as u32).max(1);
        let taken = want.min(avail);
        if taken == 0 {
            return 0;
        }
        let amt = c.amount() - taken as f32;
        if amt <= 0.5 {
            self.set_cell(fi, ci, Cell::Comb);
            // Nothing left in it to have a colour.
            self.frames[fi].set_pollen(ci, None);
        } else {
            let cell = match c {
                // Breaking into a sealed cell leaves it open again.
                Cell::Honey(_) | Cell::CappedHoney(_) => Cell::Honey(amt),
                Cell::Nectar(_) => Cell::Nectar(amt),
                Cell::Syrup(_) => Cell::Syrup(amt),
                Cell::BeeBread(_) => Cell::BeeBread(amt),
                _ => Cell::Pollen(amt),
            };
            self.set_cell(fi, ci, cell);
        }
        taken
    }

    /// Store one unit of pollen as a band wrapping the brood ball. A part-full
    /// pollen cell already sitting in the band is topped up first (so cells fill
    /// solid rather than smearing thin); otherwise the empty comb with the
    /// smallest `nest_dist` at or beyond the brood radius `r` is opened, hugging
    /// the outside of the nest without claiming the central cells the queen lays
    /// in. If the whole ball is packed it falls back to the innermost spare cell.
    /// Kept as the one-unit reference form the batched version must match,
    /// and exercised as such by the equivalence tests.
    #[cfg(test)]
    fn store_pollen_unit(&mut self, r: f32, from: Option<pollen::Source>) -> bool {
        self.store_pollen_units(r, from, 1) > 0
    }

    /// Store up to `want` units of pollen in one cell, returning how many went
    /// in. The cell is chosen exactly as [`Hive::store_pollen_unit`] chooses
    /// it, and filling it several units at a time is identical to calling that
    /// repeatedly: the cell it picks stays the cell it would pick until the
    /// cell is full, because topping a cell up changes neither its
    /// `nest_dist` nor, while it has room, its category (a band cell that was
    /// empty comb becomes the band's part-full cell, which outranks comb).
    fn store_pollen_units(&mut self, r: f32, from: Option<pollen::Source>, want: u32) -> u32 {
        let Some((fi, ci)) = self.pollen_spot(r) else {
            return 0;
        };
        self.fill_cell(fi, ci, Resource::Pollen, from, want)
    }

    /// Keep `cand` if it beats `slot`, ties going to whatever got there first.
    ///
    /// Frames are always offered in ascending index and a frame's own
    /// candidate is already its lowest-`(y, x)` best, so "first there wins"
    /// reproduces the `(d, fi, y, x)` ordering of the whole-comb scans these
    /// searches replaced.
    fn keep_nearest(slot: &mut Option<(usize, usize, f32)>, cand: (usize, usize, f32)) {
        if slot.map(|(_, _, bd)| cand.2 < bd).unwrap_or(true) {
            *slot = Some(cand);
        }
    }

    /// The first position in frame `fi`'s centre-outward ranking that lies at
    /// or beyond the brood radius `r` — where the pollen band starts.
    ///
    /// `nest_dist` rises with the ranking's `dist2` (it is `sqrt(df² + dist2)`
    /// for a fixed frame), so the band is a contiguous tail of the ranking and
    /// a binary search finds its first cell.
    fn band_start(&self, fi: usize, r: f32) -> usize {
        let Some(order) = self.frames[fi].bits.order() else {
            return 0;
        };
        order
            .cells
            .partition_point(|&ci| self.nest_dist_ci(fi, ci as usize) + 1e-3 < r)
    }

    /// The cell `store_pollen_unit` would drop its next load into.
    fn pollen_spot(&self, r: f32) -> Option<(usize, usize)> {
        let mut band_partial: Option<(usize, usize, f32)> = None;
        let mut any_partial: Option<(usize, usize, f32)> = None;
        let mut band_comb: Option<(usize, usize, f32)> = None;
        let mut any_comb: Option<(usize, usize, f32)> = None;
        for fi in 0..self.frames.len() {
            let bits = &self.frames[fi].bits;
            let Some(order) = bits.order() else { continue };
            // Nothing to offer from this frame at all: skip the band search.
            let has_partial = bits.any(&[P_PARTIAL_POLLEN]);
            let has_comb = bits.any(&[P_COMB]);
            if !has_partial && !has_comb {
                continue;
            }
            let start = self.band_start(fi, r);
            if has_partial {
                if let Some(p) = bits.first_rank_from(&[P_PARTIAL_POLLEN], 0) {
                    let ci = order.cells[p] as usize;
                    Self::keep_nearest(&mut any_partial, (fi, ci, self.nest_dist_ci(fi, ci)));
                }
                if let Some(p) = bits.first_rank_from(&[P_PARTIAL_POLLEN], start) {
                    let ci = order.cells[p] as usize;
                    Self::keep_nearest(&mut band_partial, (fi, ci, self.nest_dist_ci(fi, ci)));
                }
            }
            if has_comb {
                if let Some(p) = bits.first_rank_from(&[P_COMB], 0) {
                    let ci = order.cells[p] as usize;
                    Self::keep_nearest(&mut any_comb, (fi, ci, self.nest_dist_ci(fi, ci)));
                }
                if let Some(p) = bits.first_rank_from(&[P_COMB], start) {
                    let ci = order.cells[p] as usize;
                    Self::keep_nearest(&mut band_comb, (fi, ci, self.nest_dist_ci(fi, ci)));
                }
            }
        }
        band_partial
            .or(band_comb)
            .or(any_partial)
            .or(any_comb)
            .map(|(fi, ci, _)| (fi, ci))
    }

    /// The cell in frame `fi` to drop the next nectar unit into: the part-full
    /// nectar cell furthest from the frame centre (topped up so cells complete),
    /// else the outermost empty comb.
    #[cfg(test)]
    fn fillable_nectar_cell(&self, fi: usize) -> Option<(usize, usize)> {
        self.fillable_cell(fi, OpenStore::Nectar)
            .map(|ci| (ci % FRAME_COLS, ci / FRAME_COLS))
    }

    /// As [`Hive::fillable_nectar_cell`], topping up part-full cells of
    /// whichever store `same` picks out. Returns a cell index.
    fn fillable_cell(&self, fi: usize, same: OpenStore) -> Option<usize> {
        let bits = &self.frames[fi].bits;
        let order = bits.order()?;
        Self::outermost(bits, order, &[same.partial_plane()])
            .or_else(|| Self::outermost(bits, order, &[P_COMB]))
    }

    /// The cell of `planes` furthest from the middle of the frame, ties going
    /// to the lowest cell index.
    ///
    /// The scan this replaces walked the frame row by row keeping a cell only
    /// if it was *strictly* further out, so among equally distant cells it
    /// kept the first in `(y, x)` order. The ranking sorts by distance and
    /// then by cell index, so the answer is the first set bit of the last
    /// occupied distance ring — not simply the last set bit.
    fn outermost(bits: &FrameBits, order: &CellOrder, planes: &[usize]) -> Option<usize> {
        let last = bits.last_rank(planes)?;
        let ring = order.group_start[last] as usize;
        let p = bits.first_rank_from(planes, ring)?;
        Some(order.cells[p] as usize)
    }

    /// Store one unit of nectar, packing the honey frames from the outside in
    /// and only spilling into any spare comb once they are full.
    /// Kept as the one-unit reference form the batched version must match,
    /// and exercised as such by the equivalence tests.
    #[cfg(test)]
    fn store_food_unit(&mut self) -> bool {
        self.store_open_food(false)
    }

    /// Store one unit of nectar, or of fed syrup when `syrup` is set. Both pack
    /// the same way; syrup just goes into cells of its own.
    /// Kept as the one-unit reference form the batched version must match,
    /// and exercised as such by the equivalence tests.
    #[cfg(test)]
    fn store_open_food(&mut self, syrup: bool) -> bool {
        self.store_open_food_units(syrup, None, 1) > 0
    }

    /// Store up to `want` units of nectar (or syrup) in one cell, returning how
    /// many went in.
    ///
    /// Identical to repeating [`Hive::store_open_food`]: the frame order does
    /// not depend on how full a cell is, and the chosen cell stays the
    /// outermost part-full cell of its frame — becoming one if it started as
    /// comb — until it is full.
    fn store_open_food_units(
        &mut self,
        syrup: bool,
        from: Option<pollen::Source>,
        want: u32,
    ) -> u32 {
        let same = if syrup {
            OpenStore::Syrup
        } else {
            OpenStore::Nectar
        };
        let Some((fi, ci)) = self.open_food_spot(same) else {
            return 0;
        };
        if syrup {
            let c = self.frames[fi].cells[ci];
            let room = (CELL_UNITS - c.amount()).max(0.0).round() as u32;
            let placed = want.min(room);
            if placed == 0 {
                return 0;
            }
            self.set_cell(
                fi,
                ci,
                Cell::Syrup((c.amount() + placed as f32).min(CELL_UNITS)),
            );
            placed
        } else {
            self.fill_cell(fi, ci, Resource::Nectar, from, want)
        }
    }

    /// Where the next unit of an open store goes.
    fn open_food_spot(&self, same: OpenStore) -> Option<(usize, usize)> {
        // Overflow: the honey frames are full, so spill into any spare drawn
        // comb elsewhere, filling from the outside in — the pollen frames
        // first and the brood frames (backfilling the queen's nest) only as a
        // last resort. Only empty comb / part-full cells of the same store are
        // used, so brood and existing stores are never disturbed.
        self.honey_store_spot(same).or_else(|| {
            let (brood, other): (Vec<usize>, Vec<usize>) =
                (0..self.frames.len()).partition(|&fi| is_brood_frame(fi));
            other
                .into_iter()
                .chain(brood)
                .find_map(|fi| self.fillable_cell(fi, same).map(|ci| (fi, ci)))
        })
    }

    /// The cell on the honey frames to drop the next unit of a store into,
    /// packing them in `honey_store_order`.
    fn honey_store_spot(&self, same: OpenStore) -> Option<(usize, usize)> {
        self.honey_store_order()
            .into_iter()
            .find_map(|fi| self.fillable_cell(fi, same).map(|ci| (fi, ci)))
    }

    /// House bees carry up to `budget` units of nectar that overflowed onto
    /// the brood frames up to free comb on the honey frames, emptying the cells
    /// nearest the middle of the nest first so the queen gets her laying room
    /// back. Stops when the honey frames are full. Returns the units moved.
    pub(super) fn clear_brood_nectar(&mut self, budget: u32) -> u32 {
        let mut moved = 0;
        while moved < budget {
            let Some((fi, ci)) = self.innermost_brood_nectar() else {
                break;
            };
            // Empty the whole cell before looking for the next one.
            while moved < budget && self.frames[fi].cells[ci].is_nectar() {
                let Some((dfi, dci)) = self.honey_store_spot(OpenStore::Nectar) else {
                    return moved;
                };
                // The nectar carries what it was gathered from up with it.
                let mix = self.frames[fi].honey_mix.clone();
                self.drain_cell(fi, ci, 1);
                self.fill_cell_from(dfi, dci, Resource::Nectar, None, Gain::Like(&mix), 1);
                moved += 1;
            }
        }
        moved
    }

    /// The nectar cell nearest the middle of the brood nest, if any.
    fn innermost_brood_nectar(&self) -> Option<(usize, usize)> {
        let mut src: Option<(usize, usize, f32)> = None;
        for fi in (0..self.frames.len()).filter(|&fi| is_brood_frame(fi)) {
            let bits = &self.frames[fi].bits;
            let Some(order) = bits.order() else { continue };
            if let Some(p) = bits.first_rank_from(&[P_NECTAR], 0) {
                let ci = order.cells[p] as usize;
                Self::keep_nearest(&mut src, (fi, ci, self.nest_dist_ci(fi, ci)));
            }
        }
        src.map(|(fi, ci, _)| (fi, ci))
    }

    /// Feed the colony `n` units of sugar syrup, returning how many fitted.
    ///
    /// Syrup is stored in cells of its own: the bees eat it like any open
    /// store, but it never ripens into honey and extraction leaves it in the
    /// comb, so what the beekeeper feeds can't be sold back as crop.
    pub fn feed_syrup(&mut self, n: u32) -> u32 {
        let mut placed = 0;
        while placed < n {
            let got = self.store_open_food_units(true, None, n - placed);
            if got == 0 {
                break;
            }
            placed += got;
        }
        placed
    }

    /// Store `n` units, returning how many were actually placed. For pollen the
    /// brood radius is computed once up front (adding pollen never grows it), so
    /// a whole delivery bands the nest without rescanning per cell.
    ///
    /// Public so the beekeeper can put stores in directly — a pollen patty is
    /// the same act as a forager unloading, just paid for in cash.
    pub fn store(&mut self, kind: Resource, n: u32, from: Option<pollen::Source>) -> u32 {
        let mut placed = 0;
        let pollen_r = if matches!(kind, Resource::Pollen) {
            self.brood_radius()
        } else {
            0.0
        };
        while placed < n {
            let got = match kind {
                Resource::Pollen => self.store_pollen_units(pollen_r, from, n - placed),
                _ => self.store_open_food_units(false, from, n - placed),
            };
            if got == 0 {
                break;
            }
            placed += got;
        }
        placed
    }

    /// Consume one unit of food (open nectar or fed syrup first, then honey).
    /// Returns success.
    fn take_food(&mut self) -> bool {
        self.take_food_units(1) > 0
    }

    /// Take up to `want` units of food out of a single cell, returning how many
    /// came out.
    ///
    /// Identical to repeating [`Hive::take_food`]: the cell it picks is the
    /// first of its kind in the scan order and stays so while it still holds
    /// anything (a capped cell opens on the first unit but is still honey), so
    /// draining it in one visit puts the comb in the same state.
    fn take_food_units(&mut self, want: u32) -> u32 {
        let Some((fi, ci)) = self.food_spot() else {
            return 0;
        };
        self.drain_cell(fi, ci, want)
    }

    /// The cell the colony eats from next: open nectar or fed syrup on the
    /// honey frames first, then capped honey anywhere.
    fn food_spot(&self) -> Option<(usize, usize)> {
        for &fi in &self.frame_order(FrameRole::Honey) {
            if let Some(ci) = self.frames[fi].bits.first_cell(&[P_NECTAR, P_SYRUP]) {
                return Some((fi, ci));
            }
        }
        // No fresh nectar: fall back to capped honey.
        (0..self.frames.len()).find_map(|fi| {
            self.frames[fi]
                .bits
                .first_cell(&[P_HONEY])
                .map(|ci| (fi, ci))
        })
    }

    /// Consume one unit of food from the centre of the nest outward — the
    /// winter pattern. The overwintering cluster sits over the brood nest and
    /// eats the stores nearest it first, so a cavity opens in the middle of the
    /// comb ready for the queen to lay into come spring (mirroring `lay_egg`'s
    /// centre-out order). Fresh nectar is nudged ahead of capped honey.
    /// Kept as the one-unit reference form the batched version must match,
    /// and exercised as such by the equivalence tests.
    #[cfg(test)]
    fn take_food_centre(&mut self) -> bool {
        self.take_food_centre_units(1) > 0
    }

    /// As [`Hive::take_food_centre`], emptying up to `want` units out of the
    /// one cell. Identical to repeating it: the cell's distance from the
    /// cluster does not change as it empties, and nectar stays nectar, syrup
    /// syrup and honey honey (capped or not) until the cell is bare.
    fn take_food_centre_units(&mut self, want: u32) -> u32 {
        let Some((fi, ci)) = self.centre_food_spot() else {
            return 0;
        };
        self.drain_cell(fi, ci, want)
    }

    /// The store cell nearest the winter cluster, honey penalised so fresh
    /// nectar and syrup go first.
    fn centre_food_spot(&self) -> Option<(usize, usize)> {
        let qf = self.queen_frame as f32;
        let mut best: Option<(usize, usize, f32)> = None;
        for fi in 0..self.frames.len() {
            let bits = &self.frames[fi].bits;
            let Some(order) = bits.order() else { continue };
            let (cx, cy) = self.frame_center(fi);
            // Frames sit a comb-width apart, so weight cross-frame distance:
            // the cluster empties the frame it is on before reaching sideways.
            let fdx = (fi as f32 - qf) * FRAME_COLS as f32 * 0.5;
            // Nothing on this frame can beat the best so far if even its
            // closest cell is further away. The floor is exact (the closest
            // column to the shifted centre, the closest row, and no honey
            // penalty), so a frame is only ever skipped when every cell on it
            // would have lost the `d < best` test anyway — and a tie would
            // have gone to the lower frame index we already hold.
            let near_x = (cx - fdx).clamp(0.0, (FRAME_COLS - 1) as f32);
            let floor_x = [near_x.floor(), near_x.ceil()]
                .into_iter()
                .map(|x| {
                    let dx = (x - cx) + fdx;
                    dx * dx
                })
                .fold(f32::INFINITY, f32::min);
            if best.is_some_and(|(_, _, bd)| floor_x + order.min_row_term >= bd) {
                continue;
            }
            let mut frame_best: Option<(usize, usize, f32)> = None;
            if fdx == 0.0 {
                // The queen's own frame: the distance is exactly the ranking's
                // `dist2`, so the nearest cell of each class is the first set
                // bit of its plane and no cell has to be looked at. The honey
                // penalty is the same for every honey cell, so it does not
                // disturb the ordering within either class.
                if let Some(p) = bits.first_rank_from(&[P_NECTAR, P_SYRUP], 0) {
                    let ci = order.cells[p] as usize;
                    Self::keep_nearer_cell(&mut frame_best, (fi, ci, order.dist2[p]));
                }
                if let Some(p) = bits.first_rank_from(&[P_HONEY], 0) {
                    let ci = order.cells[p] as usize;
                    Self::keep_nearer_cell(&mut frame_best, (fi, ci, order.dist2[p] + 16.0));
                }
            } else {
                bits.for_each_cell(&[P_NECTAR, P_SYRUP, P_HONEY], |ci| {
                    let dx = ((ci % FRAME_COLS) as f32 - cx) + fdx;
                    let dy = ((ci / FRAME_COLS) as f32 - cy) * 2.0;
                    let bias = if self.frames[fi].cells[ci].is_honey() {
                        16.0
                    } else {
                        0.0
                    };
                    Self::keep_nearer_cell(&mut frame_best, (fi, ci, dx * dx + dy * dy + bias));
                });
            }
            if let Some(cand) = frame_best {
                Self::keep_nearest(&mut best, cand);
            }
        }
        best.map(|(fi, ci, _)| (fi, ci))
    }

    /// Keep `cand` if it is nearer than `slot`, or equally near but in a lower
    /// cell — the tie-break a row-major scan gave for free.
    fn keep_nearer_cell(slot: &mut Option<(usize, usize, f32)>, cand: (usize, usize, f32)) {
        let better = match slot {
            None => true,
            Some((_, bci, bd)) => cand.2 < *bd || (cand.2 == *bd && cand.1 < *bci),
        };
        if better {
            *slot = Some(cand);
        }
    }

    /// Take one unit of pollen for the nurses. Cured bee bread goes first —
    /// that is what a nurse can actually digest into brood food — and only once
    /// the cured stores are gone do they fall back on raw pollen still waiting
    /// to be worked.
    fn take_pollen(&mut self) -> bool {
        let order = self.frame_order(FrameRole::Pollen);
        for planes in [[P_BREAD], [P_POLLEN_RAW]] {
            for &fi in &order {
                if let Some(ci) = self.frames[fi].bits.first_cell(&planes) {
                    self.drain_cell(fi, ci, 1);
                    return true;
                }
            }
        }
        false
    }

    /// Cure packed pollen into bee bread, spending a unit `budget` the way
    /// [`Hive::ripen`] does.
    ///
    /// Only a cell the bees have finished packing is worth curing, so a
    /// part-full cell is left alone to be topped up. Curing costs a unit of the
    /// colony's food: the house bees glaze the rammed pollen with a little
    /// honey before they seal it, and it is that glaze (with the lactic
    /// ferment under it) that turns a perishable cell of pollen into brood food
    /// that keeps. A colony with nothing to spare leaves its pollen raw.
    /// Returns the budget actually spent.
    fn cure_bee_bread(&mut self, budget: f32) -> f32 {
        let mut left = budget;
        for fi in 0..self.frames.len() {
            // Curing a cell clears its `P_CURE_READY` bit and paying for it
            // only ever empties *food* cells, so asking for the frame's first
            // candidate again walks the frame in the same row-major order the
            // scan did, without revisiting anything.
            while left >= POLLEN_CELL_UNITS - 0.5 {
                let Some(ci) = self.frames[fi].bits.first_cell(&[P_CURE_READY]) else {
                    break;
                };
                if self.counts.food() == 0 || !self.take_food() {
                    return budget - left;
                }
                self.day.honey_curing += 1.0;
                let amt = self.frames[fi].cells[ci].amount();
                self.set_cell(fi, ci, Cell::BeeBread(amt));
                left -= amt;
            }
            if left < POLLEN_CELL_UNITS - 0.5 {
                break;
            }
        }
        budget - left
    }

    /// The queen lays an egg in the innermost empty comb of the whole reachable
    /// nest — the empty cell with the smallest `nest_dist`, measured across
    /// frames — so the brood grows as one rounded ball spreading outward (and
    /// up, below any excluder) instead of filling one frame before the next. A
    /// small bias keeps her laying a run on the frame face she is already on
    /// before she steps across to the neighbouring one, so she works a patch of
    /// comb like a real queen rather than flitting between the two symmetric
    /// brood frames on every egg (which read as her teleporting in the side-on
    /// view). Among comparably central cells she also prefers the ones nearest
    /// where she stands, so she works around the nest in a contiguous spiral
    /// instead of zig-zagging across the brood ball to whichever rim cell the
    /// scan reaches first. If the centre is packed she keeps moving out until
    /// she finds room, so she is never truly space-bound while any comb is
    /// free. Needs pollen on hand to feed the coming larva.
    /// Kept as the one-unit reference form the batched version must match,
    /// and exercised as such by the equivalence tests.
    #[cfg(test)]
    fn lay_egg(&mut self) -> bool {
        self.lay_eggs(1) > 0
    }

    /// Lay up to `n` eggs, returning how many were laid.
    ///
    /// Each egg is placed by a fresh search, because laying one changes where
    /// the next goes: the cell just used stops being comb, the queen moves,
    /// and feeding the coming larva empties a pollen cell back to comb that
    /// may now be the most central spare cell there is.
    fn lay_eggs(&mut self, n: u32) -> u32 {
        let mut laid = 0;
        while laid < n {
            let Some((fi, ci)) = self.lay_spot() else {
                break;
            };
            if self.counts.pollen == 0 || !self.take_pollen() {
                break; // no nurse food
            }
            self.set_cell(fi, ci, Cell::Egg { age: 0 });
            self.queen_frame = fi;
            self.queen_cell = (ci % FRAME_COLS, ci / FRAME_COLS);
            laid += 1;
        }
        laid
    }

    /// The cell the queen lays in next.
    fn lay_spot(&self) -> Option<(usize, usize)> {
        let hi = self.queen_frame_limit();
        let (qx, qy) = (self.queen_cell.0 as f32, self.queen_cell.1 as f32);
        let mut best: Option<(usize, usize, f32)> = None;
        for fi in 0..hi {
            let bits = &self.frames[fi].bits;
            let Some(order) = bits.order() else { continue };
            // Cells on her current frame are favoured by up to a frame's worth
            // of reach, so she only crosses to another face once this one has
            // no comparably central comb left. The bonus is fullest right beside
            // her and tapers with distance, so she lays in a contiguous spiral
            // rather than zig-zagging to whichever rim cell the scan reaches
            // first, without lingering on a face longer than before.
            if fi == self.queen_frame {
                // Her bonus depends on where she is standing, so this one face
                // has to be measured cell by cell — but only its empty comb,
                // and the rest of the stack is untouched.
                let mut frame_best: Option<(usize, usize, f32)> = None;
                bits.for_each_cell(&[P_COMB], |ci| {
                    let (x, y) = ((ci % FRAME_COLS) as f32, (ci / FRAME_COLS) as f32);
                    let reach = (x - qx).hypot((y - qy) * 2.0);
                    let d = self.nest_dist_ci(fi, ci)
                        - (FRAME_GAP - LAY_REACH * reach.min(LAY_REACH_MAX));
                    Self::keep_nearer_cell(&mut frame_best, (fi, ci, d));
                });
                if let Some(cand) = frame_best {
                    Self::keep_nearest(&mut best, cand);
                }
            } else if let Some(p) = bits.first_rank_from(&[P_COMB], 0) {
                // Everywhere else the score is just `nest_dist`, which rises
                // with the ranking, so the frame's best cell is the first set
                // bit of its empty-comb plane.
                let ci = order.cells[p] as usize;
                Self::keep_nearest(&mut best, (fi, ci, self.nest_dist_ci(fi, ci)));
            }
        }
        best.map(|(fi, ci, _)| (fi, ci))
    }

    /// Cap full nectar cells into honey, spending a unit `budget`. A cell is
    /// only ripened once it is filled to `CELL_UNITS` (bees dehydrate and cap a
    /// cell as a whole), and capping it spends that many units of budget, so the
    /// units-per-day ripening rate is unchanged by the cell payload. Returns the
    /// budget actually spent so the caller can carry the remainder — otherwise a
    /// per-step budget smaller than a full cell would be silently thrown away
    /// and nectar would never cap.
    fn ripen(&mut self, budget: f32) -> f32 {
        self.convert_ready(budget, P_RIPE_NECTAR, Cell::Honey)
    }

    /// Walk the cells a pass has marked as ready — the candidate plane is kept
    /// in step at mutation time, so this touches only the cells that qualify —
    /// and convert each until `budget` runs out.
    ///
    /// Frames are taken in order and each frame row by row, exactly as the
    /// whole-comb scan did, and converting a cell clears its candidate bit, so
    /// asking repeatedly for the frame's first candidate walks each frame once.
    fn convert_ready(&mut self, budget: f32, plane: usize, to: fn(f32) -> Cell) -> f32 {
        let mut left = budget;
        for fi in 0..self.frames.len() {
            if left < CELL_UNITS - 0.5 {
                break;
            }
            while left >= CELL_UNITS - 0.5 {
                let Some(ci) = self.frames[fi].bits.first_cell(&[plane]) else {
                    break;
                };
                let amt = self.frames[fi].cells[ci].amount();
                self.set_cell(fi, ci, to(amt));
                left -= amt;
            }
        }
        budget - left
    }

    /// Seal ripe honey cells under a wax capping, spending a unit `budget` the
    /// same way [`Hive::ripen`] does. Capping is a separate, later job from
    /// ripening — bees dehydrate a cell first and only draw wax over it once it
    /// is finished — so a freshly ripened cell reads as open gold for a while
    /// before it whitens over. Only full cells are worth sealing; a part-filled
    /// one is still being topped up. Returns the budget actually spent.
    fn cap_honey(&mut self, budget: f32) -> f32 {
        self.convert_ready(budget, P_CAP_READY, Cell::CappedHoney)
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

    /// The next bare cell to draw comb into within `fi`, with its distance (in
    /// display-scaled cells) from the middle of the top bar. Comb always
    /// attaches to something solid: bees hang it from the top bar and extend it
    /// from comb already drawn, so a cell is only buildable if it is in the top
    /// row or touches existing comb. Of those, the one nearest the middle of the
    /// top bar is chosen, so a sheet grows down from the bar as a rounded lobe
    /// that widens to the side bars and reaches the bottom corners last.
    fn build_target(&self, fi: usize) -> Option<BuildTarget> {
        let rows = self.frames[fi].rows;
        let frame = &self.frames[fi];
        let ax = (FRAME_COLS as f32 - 1.0) / 2.0;
        let drawn = |x: i32, y: i32| {
            x >= 0
                && y >= 0
                && (x as usize) < FRAME_COLS
                && (y as usize) < rows
                && !frame.get(x as usize, y as usize).is_bare()
        };
        let mut best: Option<BuildTarget> = None;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                if !frame.get(x, y).is_bare() {
                    continue;
                }
                let dx = x as f32 - ax;
                let dy = y as f32 * 2.0;
                let d = dx.hypot(dy);
                if best.is_some_and(|(_, bd)| d >= bd) {
                    continue;
                }
                let (xi, yi) = (x as i32, y as i32);
                let buildable = y == 0
                    || [
                        (-1, 0),
                        (1, 0),
                        (0, -1),
                        (0, 1),
                        (-1, -1),
                        (1, -1),
                        (-1, 1),
                        (1, 1),
                    ]
                    .iter()
                    .any(|&(ox, oy)| drawn(xi + ox, yi + oy));
                if buildable {
                    best = Some(((x, y), d));
                }
            }
        }
        best
    }

    /// Draw one bare cell into empty comb. Builders finish the nest before
    /// running ahead: a super is only worked once the box below it is mostly
    /// drawn. Within a box every frame's comb grows at once, but the outer ones
    /// lag the centre (see `BUILD_OUTER_LAG`), so the middle frames start first
    /// and their neighbours take up building as the comb beside them grows.
    /// Each box up lags the one below by `BUILD_BOX_LAG`, so once a super opens
    /// its centre is drawn alongside the lower box's outer frames.
    #[cfg(test)]
    fn build_one(&mut self) -> bool {
        self.build_one_planned(&mut BuildPlan::default())
    }

    /// [`Hive::build_one`], reusing `plan`'s per-frame targets across a run of
    /// builds so only the frame just built on is rescanned. `plan` must not
    /// outlive any other change to which cells are bare.
    fn build_one_planned(&mut self, plan: &mut BuildPlan) -> bool {
        plan.targets.resize(self.frames.len(), None);
        let mut best: Option<(usize, (usize, usize), f32)> = None;
        for box_i in 0..self.boxes() {
            if box_i > 0 && self.box_drawn_frac(box_i - 1) < BOX_BUILD_THRESHOLD {
                break;
            }
            let start = box_i * FRAMES_PER_BOX;
            let end = (start + FRAMES_PER_BOX).min(self.frames.len());
            for fi in start..end {
                let target = *plan.targets[fi].get_or_insert_with(|| self.build_target(fi));
                if let Some((cell, d)) = target {
                    let score =
                        d + BUILD_OUTER_LAG * frame_outerness(fi) + BUILD_BOX_LAG * box_i as f32;
                    if best.is_none_or(|(_, _, bs)| score < bs) {
                        best = Some((fi, cell, score));
                    }
                }
            }
        }
        let Some((fi, (x, y), _)) = best else {
            return false;
        };
        self.set_cell_xy(fi, x, y, Cell::Comb);
        plan.targets[fi] = None;
        true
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
        for plane in BROOD_PLANES {
            for fi in 0..self.frames.len() {
                // The brood planes are kept in step as cells change, so this
                // walks only the cells of that stage, in the same row-major
                // order the full scan did. Clearing one drops it out of the
                // plane, so asking for the first again never repeats a cell.
                while left > 0 {
                    let Some(ci) = self.frames[fi].bits.first_cell(&[plane]) else {
                        break;
                    };
                    self.set_cell(fi, ci, Cell::Comb);
                    left -= 1;
                    lost += 1;
                }
                if left == 0 {
                    return lost;
                }
            }
        }
        lost
    }

    /// Take `n` adults off the colony, nearest the end of their lives first,
    /// returning how many were lost. Used when the larder cannot feed them.
    fn kill_bees(&mut self, n: usize) -> usize {
        let n = n.min(self.bees.len());
        if n == 0 {
            return 0;
        }
        // The oldest go first: a starving cluster loses the bees with the least
        // left in them before it loses the young ones.
        self.bees.sort_unstable_by_key(|b| b.dies);
        let now = self.now;
        let day = &mut self.day;
        for bee in &self.bees[0..n] {
            day.record_death(bee.born, now, DeathCause::Starved);
        }
        self.bees.drain(0..n);
        n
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
            while left > 0 {
                let Some(ci) = self.frames[fi].bits.first_cell(&[P_LARVA]) else {
                    break;
                };
                self.set_cell(fi, ci, Cell::Comb);
                left -= 1;
                lost += 1;
            }
            if left == 0 {
                return lost;
            }
        }
        lost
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
}

#[cfg(test)]
mod tests;
