use std::path::Path;
use std::time::Duration;

// std's `Instant` panics in the browser; `web_time` is std's own on native.
use web_time::Instant;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::keys::{KeyCode, KeyEvent, KeyEventKind};
use crate::sim::drones::Congregation;
use crate::sim::flora::{Species, day_coord};
use crate::sim::hex;
use crate::sim::interior::{FRAME_COLS, FRAME_ROWS};
use crate::sim::migration::{self, Move, Stage, Vehicle};
use crate::sim::time::DAYS_PER_YEAR;
use crate::sim::wild::{self, Job, JobKind, Wild};
use crate::sim::{
    APIARY_COST, Apiary, BOX_COST, BoxKind, Clock, EXTRACTOR_COST, FEED_COST, FEED_PACK,
    FLOOR_COST, HALF_BOX_COST, HIVE_LEVY, HONEY_PER_JAR, Hive, HiveSettings, JAR_PACK,
    JAR_PACK_COST, KIT_COST, LID_COST, LOD_STEP, MIN_APIARY_DIST, MapKind, Market, Material, Month,
    MsgLevel, N_TIERS, NUC_COST, NUC_FRAMES, PATTY_COST, PATTY_PACK, QUEEN_COST, Queen, QueenGrade,
    RETAIL_BASE, RETAIL_CAP, RETAIL_DECAY, RETAIL_GAIN, Resource, SITE_FEE, Season, TICKS_PER_DAY,
    Terrain, Weather, World,
};
use crate::sim::{Honey, Stores, Winter};
use crate::storage;

mod wild_jobs;
pub use wild_jobs::JobQuote;
#[cfg(test)]
mod balance_tests;
pub mod breeding;
pub mod business;
#[cfg(test)]
mod finishing_tests;
pub mod keepers;
pub mod records;
pub mod staff;
use keepers::Workforce;

/// Where a saved game is written to / read from. Binary format (see
/// [`App::encode_save`]), no longer the old human-readable JSON.
pub const SAVE_PATH: &str = "bee_save.dat";

/// Magic bytes + format version prefixing every save file, so a future format
/// change can be detected (and old/foreign files rejected) cleanly.
const SAVE_MAGIC: &[u8; 4] = b"BEEB";
/// Bumped to 11 when the world became hexagonal: saves carry positions and the
/// fog-of-war overlay in grid coordinates whose meaning (and, on the Tasmania
/// map, whose column count) changed, so older files can't be read across.
/// Bumped to 14 when forage levels shrank from two bytes to one.
/// Bumped to 15 when frames began recording a per-cell cocoon tally.
/// Bumped to 17 when the payload became MessagePack rather than bincode.
///
/// **Bump this only when the *meaning* of what is written changes** — not
/// merely because a field was added or dropped.
///
/// Saves used to be bincode, which is positional and carries no field names: a
/// reader simply took the next bytes in order and called them whatever the
/// current struct said came next, so adding, removing or reordering a single
/// field — however deep — slid everything after it along and the rest of the
/// file decoded as nonsense. Every change, however small, therefore had to
/// bump this byte and throw away the player's games, which made a long-running
/// apiary impossible to keep across a day's work.
///
/// The payload is now MessagePack written with named fields (structs as maps,
/// enum variants by name), which is self-describing, so the format tolerates
/// the ordinary run of changes on its own:
///
/// * **A new field** is simply absent from older saves. Mark it
///   `#[serde(default)]` (or `default = "…"`) and old files load with it at
///   its default — this is now the *rule* for every field added to anything
///   reachable from [`SaveGame`], and the only thing the compiler can't
///   enforce for you.
/// * **A dropped field** is still present in older saves and is ignored.
/// * **Reordering** fields, or enum variants, no longer matters at all; a
///   variant is written by name, so new ones can be added anywhere.
///
/// What it does *not* survive is a change of meaning: renaming a field or
/// variant, changing a field's type, or keeping the shape while changing how
/// the numbers in it are read (the hex-grid rework, or forage levels shrinking
/// from two bytes to one). Those still need this byte bumped, because a save
/// that decodes cleanly into the wrong world is far worse than one that is
/// turned away at the door.
///
/// **18 is S12's bump.** Nothing about the save *format* changed, but the
/// island underneath it did: terrain is now cut from TASVEG rather than from
/// Perlin noise, so `Terrain` moves on nearly every tile, a new `Moor`
/// variant exists, the flora menus key off vegetation, and the towns come
/// from the surveyed urban extent instead of from discs. Forage levels are
/// stored positionally against `flora_sites`, and that list is now a
/// different list, so a version-17 save decoded into a version-18 world
/// would put a half-worked patch's level onto an unrelated patch.
///
/// That is why new saves are written as 18 — but see
/// [`MIN_READABLE_SAVE_VERSION`], because it is *not* a reason to turn the
/// older ones away.
const SAVE_VERSION: u8 = 18;

/// The oldest format this build will still open.
///
/// Version 17 is readable because the only thing that changed under it is
/// which tiles the forage levels belong to, and [`apply_forage`] already
/// drops a forage list whose length does not match the regenerated world and
/// keeps the fresh levels instead. So a 17 either lands its forage where it
/// left it, or starts the island at full bloom; it cannot land a half-worked
/// patch's level on an unrelated patch, which was the thing worth preventing.
///
/// The owner has ruled that an old save coming back with wrong forage levels
/// is acceptable, and that save-scumming to refill flowers is explicitly not
/// a concern. Refusing the file outright is a *worse* outcome than the one he
/// accepted, not a safer one: it costs the player the apiary, the wallet and
/// the clock as well as the forage. Hence a floor rather than an equality
/// check.
///
/// Raise this only for a change the reader genuinely cannot survive — one
/// where the bytes decode into a plausible but wrong game. A version below it
/// is still refused with a clear message, because a silent mis-read is worse
/// than a closed door.
const MIN_READABLE_SAVE_VERSION: u8 = 17;

/// How many numbered save slots the menu offers, alongside the quick save and
/// the autosave. Five is enough to keep a few seasons or a few experiments
/// side by side without turning the menu into a filing cabinet.
pub const NUM_SAVE_SLOTS: usize = 5;

/// One place a game can be saved to. Slots are plain files in the working
/// directory; the quick slot is the historical [`SAVE_PATH`], so saves made
/// before slots existed still load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveSlot {
    /// F5/F9's single slot — the one the game has always used.
    Quick,
    /// Written by the game itself when a season turns. Kept apart from the
    /// quick slot so an autosave can never overwrite a deliberate save.
    Auto,
    /// A numbered slot the player picks from the menu, 0-based.
    Numbered(usize),
}

impl SaveSlot {
    /// Every slot the menu shows, in the order it shows them.
    pub fn all() -> Vec<SaveSlot> {
        let mut v = vec![SaveSlot::Quick, SaveSlot::Auto];
        v.extend((0..NUM_SAVE_SLOTS).map(SaveSlot::Numbered));
        v
    }

    /// The name of the file this slot lives in.
    pub fn file_name(self) -> String {
        match self {
            SaveSlot::Quick => SAVE_PATH.to_string(),
            SaveSlot::Auto => "bee_save_auto.dat".to_string(),
            SaveSlot::Numbered(i) => format!("bee_save_{}.dat", i + 1),
        }
    }

    /// The file this slot lives in, under the working directory (where the
    /// game has always kept its save).
    pub fn path(self) -> std::path::PathBuf {
        self.path_in(std::path::Path::new("."))
    }

    /// The file this slot lives in under `dir`. Kept separate so tests can put
    /// a whole set of slots somewhere temporary.
    pub fn path_in(self, dir: &std::path::Path) -> std::path::PathBuf {
        dir.join(self.file_name())
    }

    /// What the player sees this slot called.
    pub fn label(self) -> String {
        match self {
            SaveSlot::Quick => "Quick save".to_string(),
            SaveSlot::Auto => "Autosave".to_string(),
            SaveSlot::Numbered(i) => format!("Slot {}", i + 1),
        }
    }

    /// Whether the game may write here on the player's say-so. The autosave is
    /// the game's own, so the menu offers it for loading only.
    pub fn player_writable(self) -> bool {
        !matches!(self, SaveSlot::Auto)
    }
}

/// What the menu knows about a slot without loading it: enough of a description
/// to tell one save from another at a glance.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotInfo {
    pub slot: SaveSlot,
    /// `None` when the file isn't there; `Some(Err(_))` when it is but can't be
    /// read (a save from an older version, say), so the menu can say so rather
    /// than pretending the slot is empty.
    pub state: Option<Result<SlotSummary, String>>,
}

impl SlotInfo {
    /// True when this slot holds a game that can actually be loaded.
    pub fn loadable(&self) -> bool {
        matches!(self.state, Some(Ok(_)))
    }
}

/// The headline facts about a saved game, read out of the save itself.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotSummary {
    pub year: u64,
    pub month: Month,
    pub day_of_month: u64,
    pub season: Season,
    pub map: MapKind,
    pub wallet: u64,
    pub apiaries: usize,
    pub hives: usize,
    pub bees: usize,
}

impl SlotSummary {
    /// A one-line description for the slot table.
    pub fn line(&self) -> String {
        format!(
            "Year {} \u{2014} {} {} \u{00b7} {} hive{} in {} apiar{} \u{00b7} ${}",
            self.year,
            self.month.name(),
            self.day_of_month + 1,
            self.hives,
            if self.hives == 1 { "" } else { "s" },
            self.apiaries,
            if self.apiaries == 1 { "y" } else { "ies" },
            self.wallet
        )
    }

    /// The map a save was made on, named.
    pub fn map_name(&self) -> &'static str {
        match self.map {
            MapKind::Tasmania => "Tasmania",
            MapKind::Procedural { .. } => "Procedural island",
            MapKind::TestMap => "Test map",
        }
    }
}

/// How many game-days into spring a test-map game starts.
const TEST_MAP_DAYS_IN: u64 = 8;

/// The sandbox starts the player with this much money to buy woodenware.
const STARTING_WALLET: u64 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewMode {
    /// The top-down overworld map: the shared foraging landscape, with each
    /// apiary shown as a single icon. Selecting an apiary icon opens the
    /// zoomed-in [`ViewMode::Apiary`] view.
    Overworld,
    /// The zoomed-in grounds of the selected apiary: an illustrative view that
    /// draws every hive it holds as a little box stack, with their foragers
    /// streaming off toward the real bearings they're working out on the map.
    Apiary,
    Hive,
    Resource,
    /// The operation dashboard: every colony the player owns, listed by what
    /// they *believe* is in it rather than what is true. The home screen of the
    /// attention economy — you triage from here and spend working days on the
    /// colonies you choose to go and open.
    Operation,
}

const SCOUT_RANGE_MIN: f32 = 6.0;
const SCOUT_RANGE_MAX: f32 = 70.0;

/// Below this air temperature bees will not leave the hive at all.
const FORAGE_COLD_CUTOFF: f32 = 9.0;
/// At or above this temperature warmth no longer limits foraging.
const FORAGE_WARM_ENOUGH: f32 = 16.0;
/// Daylight fraction (see `Clock::light`) at or above which light no longer
/// holds bees back. Real foragers get going soon after sunrise rather than
/// waiting for the sun to climb to its noon peak, so willingness ramps up over
/// the first slice of morning light and then plateaus for the rest of the day
/// (weather and warmth permitting) instead of tracking the solar curve all the
/// way to midday.
const FORAGE_FULL_LIGHT: f32 = 0.3;

/// A single player-adjustable colony setting, in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingField {
    Season,
    PollenRatio,
    Gatherer,
    Water,
    Scout,
    EggRate,
    TargetEmpty,
    ScoutRange,
}

impl SettingField {
    /// The settings the player can actually reach, in display order.
    ///
    /// [`SettingField::EggRate`] is deliberately absent: since S2 the queen's
    /// laying rate is set by day length, pollen, nurses and stores, not by a
    /// slider — a beekeeper cannot tell a queen to lay less. The variant and
    /// the underlying `HiveSettings::egg_rate` field stay so that saves written
    /// with it still load; G12 retires the settings screen altogether.
    pub const ALL: [SettingField; 7] = [
        SettingField::Season,
        SettingField::PollenRatio,
        SettingField::Gatherer,
        SettingField::Water,
        SettingField::Scout,
        SettingField::TargetEmpty,
        SettingField::ScoutRange,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingField::Season => "Season",
            SettingField::PollenRatio => "Forage aim",
            SettingField::Gatherer => "Gatherers",
            SettingField::Water => "Water crew",
            SettingField::Scout => "Scouts",
            SettingField::EggRate => "Egg rate",
            SettingField::TargetEmpty => "Empty comb",
            SettingField::ScoutRange => "Scout range",
        }
    }

    /// Normalised 0..=1 value, used to draw the slider bar.
    pub fn frac(self, s: &HiveSettings) -> f32 {
        match self {
            SettingField::Season => 0.0,
            SettingField::PollenRatio => s.pollen_ratio,
            SettingField::Gatherer => s.gatherer_frac,
            SettingField::Water => s.water_frac,
            SettingField::Scout => s.scout_frac,
            SettingField::EggRate => s.egg_rate,
            SettingField::TargetEmpty => s.target_empty,
            SettingField::ScoutRange => ((s.scout_range - SCOUT_RANGE_MIN)
                / (SCOUT_RANGE_MAX - SCOUT_RANGE_MIN))
                .clamp(0.0, 1.0),
        }
    }

    pub fn display(self, s: &HiveSettings) -> String {
        match self {
            SettingField::Season => String::new(),
            SettingField::ScoutRange => format!("{:.0}", s.scout_range),
            SettingField::PollenRatio => format!(
                "{:.0}%pln {:.0}%nec",
                s.pollen_ratio * 100.0,
                (1.0 - s.pollen_ratio) * 100.0
            ),
            other => format!("{:.0}%", other.frac(s) * 100.0),
        }
    }
}

fn step(v: &mut f32, delta: f32, lo: f32, hi: f32) {
    *v = (*v + delta).clamp(lo, hi);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Speed {
    Paused,
    X1,
    X2,
    X4,
    X8,
    X16,
    X32,
    X64,
    X256,
}

impl Speed {
    pub fn tick_interval(self) -> Option<Duration> {
        // 1x is deliberately gentle so the interior view is easy to follow;
        // each higher tier doubles the tick rate.
        match self {
            Speed::Paused => None,
            Speed::X1 => Some(Duration::from_micros(200_000)),
            Speed::X2 => Some(Duration::from_micros(100_000)),
            Speed::X4 => Some(Duration::from_micros(50_000)),
            Speed::X8 => Some(Duration::from_micros(25_000)),
            Speed::X16 => Some(Duration::from_micros(12_500)),
            // 32× exists to make performance work visible: a game-day in
            // about 12 seconds. A 60 ms frame owes ten ticks at this rate
            // (see `catch_up_budget`).
            Speed::X32 => Some(Duration::from_micros(6_250)),
            // The fast-forward speeds, for getting through a quiet stretch:
            // a game-day in about six seconds, and in about a second and a
            // half. Above 16× every hive but an open one runs in the fast
            // tier (see `App::hive_detailed`).
            Speed::X64 => Some(Duration::from_nanos(3_125_000)),
            Speed::X256 => Some(Duration::from_nanos(781_250)),
        }
    }

    /// Most ticks a front end's frame pump should run in one frame at this
    /// speed: enough that a 60 ms frame on a slow display still keeps up, and
    /// never fewer than ten, the budget every speed up to 32× was sized for.
    /// The pump clamps its backlog to the same budget, so a hitch is dropped
    /// rather than replayed.
    pub fn catch_up_budget(self) -> u32 {
        const SLOW_FRAME: Duration = Duration::from_millis(60);
        self.tick_interval().map_or(0, |per| {
            (SLOW_FRAME.as_secs_f64() / per.as_secs_f64())
                .ceil()
                .max(10.0) as u32
        })
    }

    /// Whether this is one of the speeds above 16×, where only the hive open
    /// in the interior view is stepped in full (ROADMAP §3).
    pub fn is_fast_forward(self) -> bool {
        matches!(self, Speed::X32 | Speed::X64 | Speed::X256)
    }

    pub fn label(self) -> &'static str {
        match self {
            Speed::Paused => "Paused",
            Speed::X1 => "1x",
            Speed::X2 => "2x",
            Speed::X4 => "4x",
            Speed::X8 => "8x",
            Speed::X16 => "16x",
            Speed::X32 => "32x",
            Speed::X64 => "64x",
            Speed::X256 => "256x",
        }
    }
}

/// What a booked move would cost and its timing, for the booking dialog.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveEstimate {
    pub km: f32,
    /// Fuel for the round trip, charged as the vehicle leaves.
    pub cost: u64,
    pub depart: u64,
    /// When the hives open up at the new yard.
    pub arrive: u64,
}

/// One selectable row in the market/supplies overlay. Market actions come
/// first, then buyable woodenware by tier. Built by [`App::shop_rows`] so the
/// renderer and input handler agree on ordering.
#[derive(Clone, Copy, Debug)]
pub enum ShopRow {
    /// Sell all bulk (extracted) honey at the current bulk price.
    SellBulk,
    /// Pack as many jars as bulk honey and empty jars allow.
    PackJars,
    /// Buy a honey extractor (hidden once the apiary owns one).
    BuyExtractor,
    /// Buy a pack of empty jars.
    BuyJars,
    /// Buy a nucleus colony — four frames of bees with a laying queen — hived
    /// straight into the yard on a spare box, lid and floor from its stores.
    Nuc,
    /// Buy a complete hive kit — box, lid and floor — of the given tier in one
    /// go, at a small discount over the three pieces bought separately.
    Kit(usize),
    /// Buy a full-depth box of the given material tier.
    Box(usize),
    /// Buy a shallow (half) box of the given tier.
    HalfBox(usize),
    /// Buy a lid of the given tier.
    Lid(usize),
    /// Buy a floor of the given tier.
    Floor(usize),
    /// Buy a vehicle for moving hives.
    Vehicle(Vehicle),
}

impl ShopRow {
    /// What this row buys, named for a toast. Sell/pack rows describe the
    /// action instead, since they are never bought in a quantity.
    pub fn name(self) -> String {
        match self {
            ShopRow::SellBulk => "bulk honey".to_string(),
            ShopRow::PackJars => "packed jars".to_string(),
            ShopRow::BuyExtractor => "honey extractor".to_string(),
            ShopRow::BuyJars => format!("jars \u{00d7}{JAR_PACK}"),
            ShopRow::Nuc => "nucleus colony".to_string(),
            ShopRow::Kit(t) => format!("{} hive kit", Material::from_tier(t).name()),
            ShopRow::Box(t) => format!("{} box", Material::from_tier(t).name()),
            ShopRow::HalfBox(t) => format!("{} half box", Material::from_tier(t).name()),
            ShopRow::Lid(t) => format!("{} lid", Material::from_tier(t).name()),
            ShopRow::Floor(t) => format!("{} floor", Material::from_tier(t).name()),
            ShopRow::Vehicle(v) => v.name().to_lowercase(),
        }
    }

    /// What one of this row costs, or `None` for the rows that sell rather than
    /// buy. Lets a caller work out how many the wallet can stand.
    pub fn unit_cost(self) -> Option<u64> {
        match self {
            ShopRow::SellBulk | ShopRow::PackJars => None,
            ShopRow::BuyExtractor => Some(EXTRACTOR_COST),
            ShopRow::BuyJars => Some(JAR_PACK_COST),
            ShopRow::Nuc => Some(NUC_COST),
            ShopRow::Kit(t) => Some(KIT_COST[t]),
            ShopRow::Box(t) => Some(BOX_COST[t]),
            ShopRow::HalfBox(t) => Some(HALF_BOX_COST[t]),
            ShopRow::Lid(t) => Some(LID_COST[t]),
            ShopRow::Vehicle(v) => Some(v.cost()),
            ShopRow::Floor(t) => Some(FLOOR_COST[t]),
        }
    }

    /// Whether buying several at once means anything. Selling and packing
    /// already work on everything the apiary has, and an apiary only ever needs
    /// the one extractor.
    pub fn stackable(self) -> bool {
        !matches!(
            self,
            ShopRow::SellBulk | ShopRow::PackJars | ShopRow::BuyExtractor | ShopRow::Vehicle(_)
        )
    }
}

/// A day's closing totals for the whole operation, kept for a week so the
/// dashboard can report *rates* rather than levels.
///
/// A level tells the player what they have; a rate tells them whether they are
/// winning. With standing fees to cover, "$41/day" is the number that actually
/// decides whether the operation is viable, and it cannot be read off a wallet
/// balance that only moves when honey happens to be sold.
#[derive(Clone, Copy, Debug)]
pub struct DayTotals {
    pub day: u64,
    pub cash: i64,
    pub honey: u64,
    pub hives: usize,
}

/// How many days of history the ledger keeps. A week smooths over the lumpiness
/// of selling — jars trickle out a few a day, bulk goes in one lot — without
/// lagging so far behind that a collapsing operation looks healthy.
pub const LEDGER_DAYS: usize = 7;

/// Most ticks one block of working time may run the world forward, so a
/// pathological travel distance can't lock a front-end up: three game-days.
const MAX_ADVANCE_TICKS: u64 = TICKS_PER_DAY * 3;

/// An inspection that has been paid for but not yet arrived at: which colony,
/// and what it cost, so the arrival can say how long the trip took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingInspect {
    ai: usize,
    hi: usize,
    /// The whole job in ticks: the drive plus the inspection.
    cost: u64,
    /// The drive part of it; zero when the truck was already in that yard.
    travel: u64,
}

pub struct App {
    pub world: World,
    /// The world seed and which map this game is, kept so a save can store just
    /// these (plus the fog overlay) and regenerate the tile grid on load rather
    /// than serialising every tile.
    seed: u32,
    map: MapKind,
    pub apiaries: Vec<Apiary>,
    /// Index of the apiary the player is currently viewing.
    pub sel_apiary: usize,
    /// Index (within the selected apiary) of the hive the player is currently
    /// viewing / interacting with.
    pub sel_hive: usize,
    /// The player's global money balance. Buying woodenware into an apiary's
    /// stores draws from this single sandbox wallet.
    pub wallet: u64,
    /// The global honey market: current comb/bulk/jar prices, drifting daily.
    pub market: Market,
    pub clock: Clock,
    pub cursor: (i32, i32),
    pub zoom: u16,
    pub view: ViewMode,
    pub speed: Speed,
    pub running: bool,
    pub last_speed: Speed,
    pub settings_mode: bool,
    pub selected_setting: usize,
    /// Which season's settings the player is currently editing.
    pub edit_season: Season,
    /// The tile currently shown in the resource side-view, if any.
    pub resource_tile: Option<(i32, i32)>,
    /// When true, a "save before quitting?" confirmation is open and captures
    /// all input until the player chooses. Runtime-only, never persisted.
    pub quit_prompt: bool,
    /// When true, the help overlay is shown; the next key dismisses it.
    /// Runtime-only, never persisted.
    pub show_help: bool,
    /// When true, the About overlay — the landscape data's credits — is
    /// shown; the next key dismisses it.
    ///
    /// This is where the terminal front end discharges the data licences'
    /// obligation to inform the player rather than only the developer (see
    /// [`crate::credits`]). Runtime-only, never persisted.
    pub show_about: bool,
    /// While the player is relocating a frame, the index of the frame they
    /// picked up. The next frame they confirm on is swapped with it.
    /// Runtime-only, never persisted.
    pub frame_swap: Option<usize>,
    /// The season at the last autosave check, used to fire an autosave when the
    /// season rolls over. Runtime-only.
    last_autosave_season: Season,
    /// A transient status message (e.g. "Game saved") with an expiry time.
    toast: Option<(String, Instant)>,
    /// The current colony banner: a message raised by the hive with its level
    /// and a wall-clock expiry, so it lingers a few seconds on screen at any sim
    /// speed. Runtime-only.
    banner: Option<(MsgLevel, String, Instant)>,
    /// When true, the colony event-log overlay is shown. Runtime-only.
    pub show_log: bool,
    /// Which apiary the beekeeper is currently standing in. Inspecting a colony
    /// somewhere else means driving there first, which costs working time — so
    /// where the truck is shapes what it is worth going to look at. `None`
    /// before the first trip of the game.
    pub truck_at: Option<usize>,
    /// Highlighted row in the operation dashboard. Runtime-only.
    pub op_sel: usize,
    /// Working time spent on inspections and travel so far, in ticks. The
    /// running cost of knowing things.
    pub work_ticks: u64,
    /// Frontend policy, not save data: the terminal retains its original economy.
    pub business_systems_enabled: bool,
    pub workforce: Workforce,
    pub business: business::Business,
    /// The trip the beekeeper has set off on but not yet finished, if any.
    ///
    /// [`App::begin_inspection`] charges the time and records the job here;
    /// [`App::finish_inspection`] is what actually opens the hive, once the
    /// world has been run forward by the cost. A front-end that wants to stay
    /// responsive while that happens (the GUI) spreads those ticks over
    /// several frames; the terminal runs them in one go. Runtime-only: a trip
    /// is over by the time anything is saved.
    pending_inspect: Option<PendingInspect>,
    /// Fees raised that the wallet could not cover. Carried rather than
    /// forgiven, so an operation that is running at a loss has to dig itself
    /// out rather than quietly ignoring the bill.
    pub arrears: u64,
    /// The season the last fees were charged for, so the bill is raised once
    /// per season however the clock is advanced.
    last_billed_season: Season,
    /// Closing totals for recent days, oldest first. Runtime-only: a rate is
    /// meaningless across a reload anyway.
    pub ledger: Vec<DayTotals>,
    /// The retail round the operation has built, in jars a day on top of
    /// [`RETAIL_BASE`]. Grows by supplying customers, slips when you don't.
    pub retail: f32,
    /// Every winter's colony losses so far, oldest first.
    pub winters: Vec<Winter>,
    /// The winter under way, while it is: opened as winter begins and moved
    /// into [`App::winters`] when spring comes.
    pub winter: Option<Winter>,
    /// Vehicles owned, for moving hives (ROADMAP §8).
    pub vehicles: Vec<Vehicle>,
    /// Hive moves booked or on the road.
    pub moves: Vec<Move>,
    next_move_id: u32,
    /// Wild colonies, swarms and bait hives (ROADMAP §12).
    pub wild: Wild,
    /// Wild-colony trips booked, in the order they will be done.
    pub jobs: Vec<Job>,
    next_job_id: u32,
    /// Where drones are gathering, refreshed daily (ROADMAP §11). Cosmetic.
    pub congregations: Vec<Congregation>,
    /// A monotonic clock started at launch, used to animate purely-decorative
    /// motion (the apiary yard's ambient bees) smoothly at render rate rather
    /// than in choppy sim ticks. Runtime-only, never persisted.
    anim_start: Instant,
    /// Wall-clock milliseconds the most recent world (re)generation took, and a
    /// count bumped each time one happens, so a front-end can report each new
    /// world once. Runtime-only, never persisted.
    pub worldgen_ms: f64,
    pub worldgen_count: u32,
    /// The game tick at the last save or load, so leaving can warn when
    /// there's progress a save doesn't have. Runtime-only, never persisted.
    last_saved_tick: u64,
    /// The material tier (0=Pine, 1=Cedar, 2=Poly) the next box the player
    /// builds will use, cycled in the hive view. Runtime-only UI preference.
    build_tier: usize,
    /// When true, the supplies-shop overlay is open, capturing input so the
    /// player can buy woodenware into the current apiary. Runtime-only.
    pub shop_mode: bool,
    /// The currently-highlighted row in the supplies shop. Runtime-only.
    pub shop_sel: usize,
    /// When true, the split-a-hive overlay is open, letting the player choose
    /// which frames to move into a new nucleus and whether to buy it a queen.
    /// Runtime-only, never persisted.
    pub split_mode: bool,
    /// Whether the split cursor is currently on the new-nucleus box (`true`) or
    /// the parent hive (`false`). The two boxes navigate as one continuous grid,
    /// left/right crossing between them. Runtime-only.
    pub split_on_nuc: bool,
    /// Cursor slot within the new nucleus box (0..`FRAMES_PER_BOX`), used when
    /// `split_on_nuc`. The parent-side cursor reuses the hive's `selected_frame`.
    /// Runtime-only.
    pub split_nuc_cursor: usize,
    /// A frame picked up for relocation in the split overlay, awaiting a drop
    /// slot (the same pick-up/drop move as the hive view). Runtime-only.
    pub split_held: Option<SplitHeld>,
    /// Parent-frame indices the player has marked to move into the new nucleus,
    /// in nucleus-slot order (capped at one deep box). Runtime-only.
    pub split_take: Vec<usize>,
    /// Whether the player has opted to buy the new nucleus a laying queen (so it
    /// isn't queenless). Runtime-only.
    pub split_buy_queen: bool,
    /// The apiaries the front end currently has on screen in enough detail to
    /// see individual bees, set afresh every frame. `None` means the front end
    /// has no opinion (the terminal, the tests), and every hive is stepped in
    /// full at the ordinary speeds. See [`App::hive_detailed`]. Runtime-only.
    pub watched: Option<Vec<usize>>,
    rng: StdRng,
}

/// A frame picked up in the split overlay, awaiting a drop slot. Mirrors the
/// hive view's move-frame feature, but can carry a frame across the parent /
/// nucleus boundary.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SplitHeld {
    /// A parent-hive frame (by frame index) being carried toward the nucleus.
    Parent(usize),
    /// A nucleus slot (index into `split_take`) being repositioned or returned.
    Nuc(usize),
}

/// A frame somewhere in the selected apiary: which hive it hangs in, and which
/// slot of that hive it hangs in. The GUI drags these around — between slots in
/// one hive, from hive to hive across the frame bench, and into a split's
/// nucleus — so the coordinates a frame is identified by are shared here rather
/// than reinvented per view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FrameRef {
    pub hive: usize,
    pub frame: usize,
}

/// A whole box somewhere in the selected apiary: which hive it is stacked on,
/// and how far up that stack it sits (`0` is the brood box on the floor). The
/// frame bench drags these the way it drags frames, so the coordinates live
/// beside [`FrameRef`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BoxRef {
    pub hive: usize,
    pub box_i: usize,
}

/// The persistable slice of the game — everything needed to restore play,
/// leaving out purely-runtime bits like the RNG and the quit flag.
///
/// Fields are written under their own names (see [`SAVE_VERSION`]), so
/// anything added here — or anywhere below it — must carry `#[serde(default)]`
/// to keep older saves loadable. The handful left without one are the fields
/// whose absence would quietly restore the *wrong* game rather than a slightly
/// emptier one: the seed and map the whole world is rebuilt from, the colonies
/// themselves, and the clock they live by. A save missing those is better
/// turned away than loaded.
#[derive(Serialize, Deserialize)]
pub struct SaveGame {
    /// The world seed + map kind the tile grid is regenerated from on load,
    /// rather than storing every tile (terrain and forage are deterministic).
    seed: u32,
    map: MapKind,
    /// The fog-of-war overlay: one bit per tile (row-major), the only per-tile
    /// *terrain* state the player changes.
    ///
    /// Taken as "nothing explored yet" if absent, which costs the player their
    /// scouting rather than their apiary.
    #[serde(default)]
    explored: Vec<u8>,
    /// Standing nectar and pollen stocks, quantised to a fraction of each
    /// patch's capacity, for the flowering tiles in `World::flora_sites` order
    /// (`[n0, p0, n1, p1, …]`).
    ///
    /// Terrain and patch *capacities* still regenerate deterministically from
    /// the seed, but how far each patch has been drawn down does not — it is
    /// the accumulated record of where the player's bees have been working.
    /// Without this, every load would hand the whole island back at full bloom,
    /// erasing the standing depletion around a well-stocked apiary (and letting
    /// a player refresh an over-grazed yard by saving and reloading).
    ///
    /// Empty on saves written before forage was persisted, in which case the
    /// regenerated levels are kept as-is.
    #[serde(default)]
    forage: Vec<u8>,
    apiaries: Vec<Apiary>,
    #[serde(default)]
    workforce: Workforce,
    #[serde(default)]
    business: business::Business,
    #[serde(default)]
    sel_apiary: usize,
    #[serde(default)]
    sel_hive: usize,
    #[serde(default = "default_wallet")]
    wallet: u64,
    /// Fees the wallet could not cover, carried between sessions like any debt.
    #[serde(default)]
    arrears: u64,
    /// The retail round built up so far — hard-won, so it is persisted.
    #[serde(default)]
    retail: f32,
    /// Winter losses (ROADMAP §8). Absent before the KPI existed.
    #[serde(default)]
    winters: Vec<Winter>,
    #[serde(default)]
    winter: Option<Winter>,
    /// Migration (ROADMAP §8). Absent before hives could be moved.
    #[serde(default)]
    vehicles: Vec<Vehicle>,
    #[serde(default)]
    moves: Vec<Move>,
    #[serde(default)]
    next_move_id: u32,
    /// Wild colonies (ROADMAP §12). Absent before there were any, and then
    /// seeded afresh on load.
    #[serde(default)]
    wild: Option<Wild>,
    #[serde(default)]
    jobs: Vec<Job>,
    #[serde(default)]
    next_job_id: u32,
    #[serde(default)]
    market: Market,
    clock: Clock,
    /// Where the player had left the cursor and the view — pure convenience,
    /// so they default happily rather than standing between an old save and
    /// the colony inside it.
    #[serde(default)]
    cursor: (i32, i32),
    #[serde(default)]
    zoom: u16,
    #[serde(default = "default_view")]
    view: ViewMode,
    #[serde(default = "default_speed")]
    speed: Speed,
    #[serde(default)]
    settings_mode: bool,
    #[serde(default)]
    selected_setting: usize,
    #[serde(default = "default_edit_season")]
    edit_season: Season,
    /// Which generation of the colony life cycle wrote this save.
    ///
    /// `0` (the default, so every save written before S2 reads as one) means
    /// the brood ages and bee lifespans inside are on the **old** time scale,
    /// where a worker took 5 game-days from egg to emergence and an adult
    /// lived 11–20 of them. [`App::apply_snapshot`] converts those to the real
    /// time scale on the way in. `1` means they are already on it.
    ///
    /// A defaulted marker rather than a [`SAVE_VERSION`] bump, deliberately:
    /// bumping the version would turn every existing save away at the door,
    /// which is the one outcome worse than a slightly stale colony.
    #[serde(default)]
    life_cycle: u8,
    /// The comb grid this save's frames are on: cells across, and cell rows in
    /// a full-depth frame.
    ///
    /// Absent from every save written before L1, which were all on the 40 × 14
    /// grid the simulation started with — hence the defaults. When these
    /// differ from this build's [`FRAME_COLS`] × [`FRAME_ROWS`],
    /// [`Hive::migrate_comb_scale`] resamples every frame on the way in.
    ///
    /// A defaulted marker rather than a [`SAVE_VERSION`] bump, for the same
    /// reason as [`SaveGame::life_cycle`]: bumping the version turns the
    /// player's games away at the door. The comb scale is exactly the kind of
    /// change that used to require it, which is why recording the grid — so
    /// the file can say what it means rather than being assumed to mean
    /// whatever this build does — is the whole point.
    #[serde(default = "legacy_frame_cols")]
    frame_cols: usize,
    #[serde(default = "legacy_frame_rows")]
    frame_rows: usize,
}

/// The life-cycle generation this build writes (see [`SaveGame::life_cycle`]).
const LIFE_CYCLE: u8 = 1;

/// The comb grid every save written before L1 is on (see
/// [`SaveGame::frame_cols`]). A fixed historical pair, not a view of the
/// current constants: it is what an *old file* means.
fn legacy_frame_cols() -> usize {
    40
}
fn legacy_frame_rows() -> usize {
    14
}

fn default_edit_season() -> Season {
    Season::Spring
}

/// Where a save that doesn't say drops the player: the overworld, which is
/// where a new game starts and the one view that is always available.
fn default_view() -> ViewMode {
    ViewMode::Overworld
}

/// A save that doesn't say what speed it was running at is picked up paused,
/// so the player chooses when the season starts moving again.
fn default_speed() -> Speed {
    Speed::Paused
}

impl SaveGame {
    /// Drop the forage stocks, reproducing a save written before they were
    /// persisted, so the backwards-compatibility path can be exercised.
    #[cfg(test)]
    pub(crate) fn clear_forage_for_test(&mut self) {
        self.forage.clear();
    }

    /// Put the colonies back on the pre-S2 time scale and drop the life-cycle
    /// marker, reproducing a save written by a build that still ran brood
    /// through 1800/3200/5000 ticks and drew adult spans from 22000..40000
    /// (×3.5 for a winter bee). The load path should then migrate it. Returns
    /// how many bees were in the apiaries when it was written.
    #[cfg(test)]
    pub(crate) fn make_legacy_for_test(&mut self) -> usize {
        use crate::sim::interior::Cell;
        self.life_cycle = 0;
        let now = self.clock.tick;
        for yard in &mut self.apiaries {
            for hive in &mut yard.hives {
                for f in &mut hive.frames {
                    for cell in f.cells.iter_mut() {
                        *cell = match *cell {
                            Cell::Egg { age } => Cell::Egg {
                                age: age.min(1_799) * 1_799 / 788,
                            },
                            Cell::Larva { age } => Cell::Larva {
                                age: age.min(1_576) * 3_199 / 1_576,
                            },
                            Cell::Capped { age } => Cell::Capped {
                                age: age.min(3_153) * 4_999 / 3_153,
                            },
                            other => other,
                        };
                    }
                    f.rebuild_bits();
                }
                for (i, b) in hive.bees.iter_mut().enumerate() {
                    // A spread across the old summer band, with every fifth
                    // bee an old-style winter bee.
                    let base = (i % 5) as f32 / 4.0;
                    let mut life = 22_000.0 + base * 18_000.0;
                    if i % 5 == 4 {
                        life *= 3.5;
                    }
                    let life = life as u64;
                    b.winter = false;
                    b.born = now.saturating_sub(life / 2);
                    b.dies = b.born + life;
                }
            }
        }
        self.apiaries
            .iter()
            .flat_map(|a| &a.hives)
            .map(|h| h.bees.len())
            .sum()
    }
}

/// The same game as some *other* build of it would have written: several of
/// this build's fields missing, and a couple it has never heard of in their
/// place. It stands in, in the tests, for the ordinary churn the save format
/// now has to absorb without costing anyone their apiary — a field added last
/// week, a field dropped next week — and it lives here rather than with the
/// tests because the fields it copies are this module's own.
#[cfg(test)]
#[derive(Serialize)]
pub(crate) struct SaveFromAnotherBuild {
    seed: u32,
    map: MapKind,
    apiaries: Vec<Apiary>,
    clock: Clock,
    wallet: u64,
    /// Fields no build of this game has ever had. A reader must step over
    /// them without complaint, the way a future build will step over the ones
    /// we drop.
    hive_scales: Vec<(usize, f32)>,
    weather_station: bool,
}

#[cfg(test)]
impl SaveFromAnotherBuild {
    pub(crate) fn from_snapshot(snap: &SaveGame) -> Self {
        Self {
            seed: snap.seed,
            map: snap.map,
            apiaries: snap.apiaries.clone(),
            clock: snap.clock,
            wallet: snap.wallet,
            hive_scales: vec![(0, 42.5), (1, 38.25)],
            weather_station: true,
        }
    }
}

/// A save as a build on a different comb grid would have written it: the same
/// colonies, but with the grid marker saying how finely *its* frames were
/// chopped up — or, with `None`, missing altogether, which is every save
/// written before L1.
///
/// Test-only scaffolding, like [`SaveFromAnotherBuild`] above. It exists
/// because the comb-scale conversion is the one load path that cannot be
/// exercised from inside a single build: the grid is a compile-time constant,
/// so the only way to produce a save on another one is to write the file by
/// hand.
#[cfg(test)]
#[derive(Serialize)]
pub(crate) struct SaveOnAnotherCombGrid {
    seed: u32,
    map: MapKind,
    pub(crate) apiaries: Vec<Apiary>,
    clock: Clock,
    wallet: u64,
    /// Carried so that the comb-scale conversion is the *only* thing the
    /// tests using this are exercising: without it a save reads as pre-S2 and
    /// the time-scale conversion rescales every brood age as well.
    life_cycle: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    frame_cols: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    frame_rows: Option<usize>,
}

#[cfg(test)]
impl SaveOnAnotherCombGrid {
    /// `grid` is the frame shape the save claims; `None` writes no marker at
    /// all, which is what a pre-L1 file looks like.
    pub(crate) fn from_snapshot(snap: &SaveGame, grid: Option<(usize, usize)>) -> Self {
        Self {
            seed: snap.seed,
            map: snap.map,
            apiaries: snap.apiaries.clone(),
            clock: snap.clock,
            wallet: snap.wallet,
            life_cycle: snap.life_cycle,
            frame_cols: grid.map(|g| g.0),
            frame_rows: grid.map(|g| g.1),
        }
    }
}

fn default_wallet() -> u64 {
    STARTING_WALLET
}

/// The world's fog-of-war as a save stores it: row-major, one bit per tile,
/// LSB-first within each byte. This is the only per-tile state a save carries;
/// gzip then shrinks the long unexplored runs to almost nothing.
///
/// The world holds the fog in exactly this packing already (see
/// [`crate::sim::world::Fog`]), so this is a copy rather than a walk over
/// seven million tiles — but the save format is unchanged, which is the point.
fn pack_explored(world: &World) -> Vec<u8> {
    world.fog_bits().to_vec()
}

/// Re-apply a packed fog overlay onto a freshly regenerated world. Tiles beyond
/// the overlay (e.g. a grid that somehow grew) default to unexplored.
fn apply_explored(world: &mut World, bits: &[u8]) {
    world.set_fog_bits(bits);
}

/// The byte that stands for a patch exactly at its seasonal target in
/// [`pack_forage`]. Codes above it leave room for a patch still settling down
/// from a richer month, up to 1.275× its target.
const FORAGE_AT_TARGET: f32 = 200.0;

/// What a patch's saved level is measured against: its seasonal target at
/// calendar position `t`, or its full capacity while it is out of bloom and
/// the target is nothing. Both are regenerated from the seed, so the load sees
/// the same one.
fn forage_scale(level_max: f32, species: Species, t: f32) -> f32 {
    let target = level_max * species.bloom_at(t);
    if target > level_max * 1e-3 {
        target
    } else {
        level_max
    }
}

/// Quantise each flowering patch's standing nectar and pollen, one byte each,
/// as a fraction of its seasonal target (see [`forage_scale`]). With ~730 000
/// patches on the Tasmania map these dominate the save, so the encoding is
/// chosen to compress: an untouched patch sits exactly on its target and so
/// always encodes as [`FORAGE_AT_TARGET`], and the island's long runs of them
/// shrink to almost nothing. Only the patches bees have worked cost anything,
/// to a precision of half a percent of the target.
fn pack_forage(world: &World, t: f32) -> Vec<u8> {
    let q = |level: f32, max: f32, species: Species| -> u8 {
        if max <= 0.0 {
            return 0;
        }
        (level / forage_scale(max, species, t) * FORAGE_AT_TARGET)
            .round()
            .clamp(0.0, u8::MAX as f32) as u8
    };
    let mut out = Vec::with_capacity(world.flora_sites.len() * 2);
    for slot in world.flora_slots() {
        match slot {
            Some(f) => {
                out.push(q(f.nectar, f.max_nectar, f.species));
                out.push(q(f.pollen, f.max_pollen, f.species));
            }
            None => out.extend_from_slice(&[0, 0]),
        }
    }
    out
}

/// Put saved forage levels back against each regenerated patch's target at
/// calendar position `t`. A save from before forage was persisted (or one
/// whose flora index no longer lines up, e.g. after a world-gen change) is
/// ignored, leaving the freshly regenerated levels in place.
///
/// Saves written before the bloom calendar moved daily were quantised against
/// a *monthly* target. Those still load — the index is what has to match, and
/// that is unchanged — but their levels come back measured against the middle
/// of the saved day rather than the middle of the saved month, so a patch can
/// restore a few percent off where it was left. It regrows within a game-day.
fn apply_forage(world: &mut World, packed: &[u8], t: f32) {
    if packed.len() != world.flora_sites.len() * 2 {
        return;
    }
    for (n, slot) in world.flora_slots_mut().iter_mut().enumerate() {
        let Some(f) = slot.as_mut() else {
            continue;
        };
        let level =
            |code: u8, max: f32| code as f32 / FORAGE_AT_TARGET * forage_scale(max, f.species, t);
        f.nectar = level(packed[n * 2], f.max_nectar);
        f.pollen = level(packed[n * 2 + 1], f.max_pollen);
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether an apiary can stand on this terrain. A **denylist of one**, and
/// written that way deliberately: open water is the only ground a hive cannot
/// have, because a hive needs somewhere dry to stand.
///
/// This used to be an allowlist — `Grass | Meadow | Forest`, with `Town` added
/// later by S13 — and it was never a design decision. It was written in August
/// when `Hill` was 0.5% of the map, so excluding hills cost nothing and nobody
/// wrote down a reason. S12 makes that accidental exclusion expensive: real
/// elevation takes `Hill` to roughly 21% of land, and the new `Terrain::Moor`
/// is a further 8.7%, so a fifth of the island would have become unbuildable
/// as a side effect of a map change, by omission from a `matches!` arm.
///
/// Inverting it to a denylist is the point. A terrain name is a crude proxy
/// for what actually decides a site, which is the forage inside
/// [`FORAGE_RADIUS`] — 12 hexes, about 2 km. Buttongrass moor really is a
/// forage desert, since sedges are wind-pollinated and a moor hex yields
/// nothing itself, but a moor tile with scrub or wet forest within reach is a
/// perfectly sound yard, and the centre tile's name cannot tell you which you
/// have.
///
/// And a poor site is a recoverable mistake rather than a dead loss: hives are
/// to become movable between apiaries in a future work package, so the player
/// who builds on bare moor is out the [`APIARY_COST`] and nothing else — the
/// colonies themselves can be walked out to better country. There is no
/// stranded investment here to protect anyone from.
///
/// So: a terrain variant added tomorrow defaults to buildable, and the thing
/// that has to be argued for in code is the exclusion. Please do not helpfully
/// turn this back into an allowlist.
pub fn apiary_can_stand_on(terrain: Terrain) -> bool {
    !matches!(terrain, Terrain::Water)
}

impl App {
    pub fn new() -> Self {
        Self::with_seed(rand::random())
    }

    /// Build a fresh game from an explicit world seed. `new` uses a random one;
    /// tests use a fixed seed so their assertions are deterministic.
    pub fn with_seed(seed: u32) -> Self {
        // The map is Tasmania by default; set BEE_MAP=procedural for the old
        // noise-generated island instead (design §11.6: procedural as an
        // alternative to the baked coastline), or BEE_MAP=test for the
        // one-tile-of-everything sampler.
        let map = match std::env::var("BEE_MAP").as_deref() {
            Ok("procedural") => MapKind::Procedural { w: 287, h: 170 },
            Ok("test") => MapKind::TestMap,
            _ => MapKind::Tasmania,
        };
        Self::with_seed_map(seed, map)
    }

    /// A fresh game on an explicit map, so the new-game menu can offer the
    /// choice the `BEE_MAP` environment variable used to be the only way to
    /// make.
    pub fn with_seed_map(seed: u32, map: MapKind) -> Self {
        let mut rng = StdRng::seed_from_u64(seed as u64);
        let started = Instant::now();
        let world = match map {
            MapKind::Procedural { w, h } => World::generate(w, h, seed, &mut rng),
            MapKind::Tasmania => World::tasmania(seed, &mut rng),
            MapKind::TestMap => World::test_map(seed, &mut rng),
        };
        let worldgen_ms = started.elapsed().as_secs_f64() * 1000.0;
        let mut clock = Clock::new();
        if map == MapKind::TestMap {
            // Far enough in that the wild fixture's sightings can be days
            // old, and still spring.
            clock.tick += TEST_MAP_DAYS_IN * crate::sim::TICKS_PER_DAY;
        }
        let mut hive = Hive::new(world.hive_pos, clock.tick, &mut rng);
        hive.water_source = world.nearest_water(world.hive_pos);
        let cursor = world.hive_pos;
        // The player starts with the extractor. It is the one purchase that
        // was never a decision: without it the only way to take a crop is to
        // sell the comb with the honey still in it, so every game began with
        // the same trip to the shop. Buying one is still how a *second*
        // apiary gets its own.
        let mut home = Apiary::with_hive(hive);
        home.stores.extractor = true;
        let wild = if map == MapKind::TestMap {
            Wild::test_fixture(&clock, seed as u64)
        } else {
            Wild::seeded(&world, world.hive_pos, &clock, seed as u64)
        };
        let mut app = App {
            world,
            seed,
            map,
            apiaries: vec![home],
            sel_apiary: 0,
            sel_hive: 0,
            wallet: STARTING_WALLET,
            market: Market::default(),
            clock,
            cursor,
            zoom: 4,
            view: ViewMode::Overworld,
            speed: Speed::X1,
            running: true,
            last_speed: Speed::X1,
            settings_mode: false,
            selected_setting: 0,
            edit_season: clock.season(),
            resource_tile: None,
            quit_prompt: false,
            show_help: false,
            show_about: false,
            frame_swap: None,
            last_autosave_season: clock.season(),
            toast: None,
            banner: None,
            show_log: false,
            truck_at: None,
            op_sel: 0,
            work_ticks: 0,
            business_systems_enabled: false,
            workforce: Workforce::new(cursor, clock.tick),
            business: business::Business::default(),
            pending_inspect: None,
            arrears: 0,
            last_billed_season: clock.season(),
            ledger: Vec::new(),
            retail: 0.0,
            winters: Vec::new(),
            winter: None,
            vehicles: Vec::new(),
            moves: Vec::new(),
            next_move_id: 0,
            wild,
            jobs: Vec::new(),
            next_job_id: 0,
            anim_start: Instant::now(),
            worldgen_ms,
            worldgen_count: 1,
            last_saved_tick: clock.tick,
            watched: None,
            build_tier: 0,
            shop_mode: false,
            shop_sel: 0,
            split_mode: false,
            split_on_nuc: false,
            split_nuc_cursor: 0,
            split_held: None,
            split_take: Vec::new(),
            split_buy_queen: false,
            rng,
            congregations: Vec::new(),
        };
        if map == MapKind::TestMap {
            app.dress_test_map();
        }
        app.refresh_drones();
        app
    }

    /// The test map's second yard, out in the wild country, and a ute to move
    /// hives between the two, so the Move hives window has something to do.
    fn dress_test_map(&mut self) {
        let pos = World::TEST_YARD2;
        let mut hive = Hive::new(pos, self.clock.tick, &mut self.rng);
        hive.water_source = self.world.nearest_water(pos);
        self.apiaries.push(Apiary::with_hive(hive));
        self.vehicles.push(Vehicle::Ute);
    }

    // --- save / load ------------------------------------------------------

    /// The hive the player is currently looking at / interacting with, resolving
    /// the selected apiary + hive indices. Central accessor introduced so the
    /// rest of the game can stop reaching for a single `App::hive` field.
    pub fn current_hive(&self) -> &Hive {
        &self.apiaries[self.sel_apiary].hives[self.sel_hive]
    }

    /// Mutable counterpart to [`current_hive`]. Note this borrows all of `self`,
    /// so code that must touch the hive *and* another field at once (e.g. the
    /// tick loop foraging against `self.world`) should index the fields directly
    /// instead of going through this accessor.
    pub fn current_hive_mut(&mut self) -> &mut Hive {
        &mut self.apiaries[self.sel_apiary].hives[self.sel_hive]
    }

    /// Seconds elapsed since launch, as a smooth wall-clock time base for
    /// decorative animation (independent of sim speed / pause).
    pub fn anim_secs(&self) -> f32 {
        self.anim_start.elapsed().as_secs_f32()
    }

    /// Show a short-lived status message in the UI.
    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_secs(4)));
    }

    /// The current status message, if one is set and hasn't expired yet.
    pub fn toast(&self) -> Option<&str> {
        match &self.toast {
            Some((m, exp)) if Instant::now() < *exp => Some(m.as_str()),
            _ => None,
        }
    }

    /// The status message as it is *stored*, expiry ignored.
    ///
    /// [`App::toast`] stops answering four wall-clock seconds after the message
    /// was set, which makes it the wrong thing for a test to read. A test that
    /// sets a message and then does real work — driving a trip frame by frame,
    /// or running one route of a comparison before the other — can cross that
    /// boundary when the suite is slow or the machine is loaded, and then fails
    /// with `None` against `Some(..)`: a verdict on the wall clock rather than
    /// on the game. This reads the message itself and never expires.
    #[cfg(test)]
    pub fn toast_message(&self) -> Option<&str> {
        self.toast.as_ref().map(|(m, _)| m.as_str())
    }

    /// Surface any message the selected hive has just raised as a banner. Player
    /// actions (adding a box, moving a frame, fitting an excluder) raise these
    /// outside `tick()`, so both front-ends drain them by hand — otherwise the
    /// message is invisible while paused, and the next `tick()` would drop it on
    /// the floor if the player had meanwhile selected another hive.
    pub fn surface_hive_banner(&mut self) {
        if let Some((level, msg)) = self.current_hive_mut().take_banner() {
            self.set_banner(level, msg);
        }
    }

    /// Show a colony banner. More important messages linger longer so the player
    /// has time to notice a swarm or a shortage before it fades.
    fn set_banner(&mut self, level: MsgLevel, msg: String) {
        let secs = match level {
            MsgLevel::Info => 5,
            MsgLevel::Notice => 8,
            MsgLevel::Alert => 12,
        };
        self.banner = Some((level, msg, Instant::now() + Duration::from_secs(secs)));
    }

    /// The current colony banner (level + text), if one is set and unexpired.
    pub fn banner(&self) -> Option<(MsgLevel, &str)> {
        match &self.banner {
            Some((lvl, m, exp)) if Instant::now() < *exp => Some((*lvl, m.as_str())),
            _ => None,
        }
    }

    /// How long until the toast or banner on screen fades, whichever goes
    /// first. `None` when neither is showing. A front-end that only redraws
    /// when something can change still needs a frame at that moment, otherwise
    /// a stale message would sit there until the next mouse move.
    pub fn notice_expiry(&self) -> Option<Duration> {
        let now = Instant::now();
        [
            self.toast.as_ref().map(|(_, exp)| *exp),
            self.banner.as_ref().map(|(_, _, exp)| *exp),
        ]
        .into_iter()
        .flatten()
        .filter(|exp| *exp > now)
        .min()
        .map(|exp| exp - now)
    }

    /// Capture the current game state into a serialisable snapshot.
    pub fn save_snapshot(&self) -> SaveGame {
        SaveGame {
            seed: self.seed,
            map: self.map,
            explored: pack_explored(&self.world),
            forage: pack_forage(
                &self.world,
                day_coord(self.world.flora_day.unwrap_or(self.clock.total_days())),
            ),
            apiaries: self.apiaries.clone(),
            workforce: self.workforce.clone(),
            business: self.business.clone(),
            sel_apiary: self.sel_apiary,
            sel_hive: self.sel_hive,
            wallet: self.wallet,
            arrears: self.arrears,
            retail: self.retail,
            winters: self.winters.clone(),
            winter: self.winter,
            vehicles: self.vehicles.clone(),
            moves: self.moves.clone(),
            next_move_id: self.next_move_id,
            wild: Some(self.wild.clone()),
            jobs: self.jobs.clone(),
            next_job_id: self.next_job_id,
            market: self.market,
            clock: self.clock,
            cursor: self.cursor,
            zoom: self.zoom,
            view: self.view,
            speed: self.speed,
            settings_mode: self.settings_mode,
            selected_setting: self.selected_setting,
            edit_season: self.edit_season,
            life_cycle: LIFE_CYCLE,
            frame_cols: FRAME_COLS,
            frame_rows: FRAME_ROWS,
        }
    }

    /// Overwrite the live game state from a snapshot (keeps the RNG and quit
    /// flag as they are). The world is regenerated from the saved seed + map and
    /// the fog overlay is re-applied; the player's honey stores etc. ride along
    /// in `apiaries`.
    pub fn apply_snapshot(&mut self, save: SaveGame) {
        self.seed = save.seed;
        self.map = save.map;
        let started = Instant::now();
        self.world = World::from_seed(save.seed, save.map);
        // Order matters: bring the flora up to the saved day *first*. A
        // rebuilt world has never reseated, and reseating resets each swapped
        // patch's levels — doing it afterwards would wipe the stocks we are
        // about to restore.
        let day = save.clock.total_days();
        self.world.settle_flora(day);
        self.worldgen_ms = started.elapsed().as_secs_f64() * 1000.0;
        self.worldgen_count += 1;
        apply_explored(&mut self.world, &save.explored);
        apply_forage(&mut self.world, &save.forage, day_coord(day));
        // Restored levels are wherever the bees left them, so every patch may
        // have regrowth owing; rebuild the queue rather than trusting it.
        self.world.wake_all_flora(day_coord(day));
        // Fog and forage have both been put back behind the mutators that
        // normally stamp a row, so the whole map is news to any view cache.
        self.world.touch_all_rows();
        self.apiaries = save.apiaries;
        self.workforce = save.workforce;
        self.business = save.business;
        if self.workforce.keepers.is_empty() {
            self.workforce = Workforce::new(
                self.apiaries.first().map_or(self.world.hive_pos, |a| a.pos),
                save.clock.tick,
            );
        }
        self.sel_apiary = save.sel_apiary.min(self.apiaries.len().saturating_sub(1));
        let hive_count = self
            .apiaries
            .get(self.sel_apiary)
            .map_or(0, |a| a.hives.len());
        self.sel_hive = save.sel_hive.min(hive_count.saturating_sub(1));
        self.wallet = save.wallet;
        self.arrears = save.arrears;
        self.retail = save.retail;
        self.winters = save.winters;
        self.winter = save.winter;
        self.vehicles = save.vehicles;
        self.moves = save.moves;
        self.next_move_id = save.next_move_id;
        self.wild = match save.wild {
            Some(mut w) => {
                w.reseed(save.seed as u64 ^ save.clock.tick);
                w
            }
            None => Wild::seeded(
                &self.world,
                self.apiaries.first().map_or(self.world.hive_pos, |a| a.pos),
                &save.clock,
                save.seed as u64,
            ),
        };
        self.jobs = save.jobs;
        self.next_job_id = save.next_job_id;
        self.market = save.market;
        // The comb grid is converted *before* `normalize_frames` gets a look
        // in: that one makes a wrongly-shaped frame safe by wiping it, so on
        // this path it must find nothing left to do.
        if (save.frame_cols, save.frame_rows) != (FRAME_COLS, FRAME_ROWS) {
            let ratio = (FRAME_COLS * FRAME_ROWS) as f32
                / (save.frame_cols * save.frame_rows).max(1) as f32;
            for mv in &mut self.moves {
                for hive in mv.cargo_mut() {
                    hive.migrate_comb_scale(save.frame_cols, save.frame_rows);
                }
            }
            for ap in &mut self.apiaries {
                for hive in &mut ap.hives {
                    hive.migrate_comb_scale(save.frame_cols, save.frame_rows);
                }
                // Honey in the shed is counted in store units like any other,
                // so it is worth fewer grams a unit on a finer grid.
                ap.stores.honey = (ap.stores.honey as f32 * ratio).round() as u32;
                ap.stores.honey_kinds.scale(ratio);
            }
            self.wild.scale_stores(ratio);
        }
        let cargo = self.moves.iter_mut().flat_map(|m| m.cargo_mut());
        for hive in self
            .apiaries
            .iter_mut()
            .flat_map(|ap| ap.hives.iter_mut())
            .chain(cargo)
            .chain(
                self.workforce
                    .keepers
                    .iter_mut()
                    .filter_map(|k| k.delivery.as_mut().map(|d| &mut d.hive)),
            )
        {
            debug_assert!(
                hive.frames_are_the_right_shape(),
                "the comb-scale conversion left a frame for normalize_frames to wipe"
            );
            hive.normalize_frames();
            // A save from before S2 holds brood ages and bee lifespans on
            // the old, inconsistent time scale; put them on this one before
            // anything reads them.
            if save.life_cycle < 1 {
                hive.migrate_life_cycle(save.clock.tick);
            }
            // Some tallies (fed syrup) aren't saved; rebuild them all.
            hive.recount();
        }
        self.clock = save.clock;
        self.cursor = save.cursor;
        self.zoom = save.zoom;
        self.view = save.view;
        self.speed = save.speed;
        self.settings_mode = save.settings_mode;
        self.selected_setting = save.selected_setting;
        self.edit_season = save.edit_season;
        self.resource_tile = None;
        self.last_autosave_season = self.clock.season();
        self.last_billed_season = self.clock.season();
        if self.speed != Speed::Paused {
            self.last_speed = self.speed;
        }
        // The pools are saved, as the day's rearing used them; only the map's
        // congregations are rebuilt.
        self.refresh_congregations();
        self.mark_saved();
    }

    /// Note that a save now holds everything up to this moment.
    fn mark_saved(&mut self) {
        self.last_saved_tick = self.clock.tick;
    }

    /// Whether time has moved on since the last save or load, so quitting now
    /// would lose something. Purchases made while paused straight after a
    /// save don't count; that's rare enough not to nag about.
    pub fn has_unsaved_progress(&self) -> bool {
        self.clock.tick != self.last_saved_tick
    }

    /// Where the quick save lives, for the toasts: a file natively, the
    /// browser on the web. `prep` is the preposition ("to", "from").
    fn save_place(prep: &str) -> String {
        if cfg!(target_arch = "wasm32") {
            format!("{prep} this browser")
        } else {
            format!("{prep} {SAVE_PATH}")
        }
    }

    /// Encode the current game into the compact binary save format: a small
    /// magic/version header followed by gzip-compressed MessagePack. This is
    /// far smaller than the old JSON (the world grid compresses especially
    /// well), and unlike the bincode it replaced it carries field names, so
    /// saves survive the ordinary run of changes (see [`SAVE_VERSION`]).
    pub fn encode_save(&self) -> Result<Vec<u8>, String> {
        Self::encode_snapshot(&self.save_snapshot())
    }

    /// Encode an explicit snapshot — shared by [`encode_save`] and tests.
    pub fn encode_snapshot(snap: &SaveGame) -> Result<Vec<u8>, String> {
        Self::encode_payload(snap)
    }

    /// The header-and-gzip wrapper around any serialisable payload. Generic
    /// only so the tests can write a *differently shaped* save — one with a
    /// field missing or an unknown one added — through the very same pipeline
    /// a future build would.
    fn encode_payload<T: Serialize>(payload: &T) -> Result<Vec<u8>, String> {
        use flate2::Compression;
        use flate2::write::GzEncoder;

        let mut out = Vec::with_capacity(1 << 16);
        out.extend_from_slice(SAVE_MAGIC);
        out.push(SAVE_VERSION);
        // Structs as maps, so every field travels under its own name.
        let gz = GzEncoder::new(out, Compression::default());
        let mut ser = rmp_serde::Serializer::new(gz).with_struct_map();
        payload.serialize(&mut ser).map_err(|e| e.to_string())?;
        ser.into_inner().finish().map_err(|e| e.to_string())
    }

    /// Encode an arbitrarily-shaped payload as if it were a save, so the
    /// tolerance of the format to added and removed fields can be tested.
    #[cfg(test)]
    pub(crate) fn encode_foreign_shape<T: Serialize>(payload: &T) -> Result<Vec<u8>, String> {
        Self::encode_payload(payload)
    }

    /// Decode bytes produced by [`encode_save`] back into a snapshot, checking
    /// the header first so stray/old files fail with a clear message.
    pub fn decode_save(bytes: &[u8]) -> Result<SaveGame, String> {
        use flate2::read::GzDecoder;
        use std::io::Read;

        if bytes.len() < 5 || &bytes[..4] != SAVE_MAGIC {
            return Err("not a bee save file".to_string());
        }
        if bytes[4] < MIN_READABLE_SAVE_VERSION || bytes[4] > SAVE_VERSION {
            let (found, ours) = (bytes[4], SAVE_VERSION);
            return Err(if found < ours {
                format!(
                    "this save is from an older build (save format {found}, this build reads \
                     {MIN_READABLE_SAVE_VERSION}-{ours}) and can't be loaded"
                )
            } else {
                format!(
                    "this save is from a newer build (save format {found}, this build reads \
                     {ours}) and can't be loaded"
                )
            });
        }
        let mut gz = GzDecoder::new(&bytes[5..]);
        let mut raw = Vec::new();
        gz.read_to_end(&mut raw).map_err(|e| e.to_string())?;
        rmp_serde::from_slice(&raw).map_err(|e| e.to_string())
    }

    /// Serialise the game to `SAVE_PATH`, using `ok_msg` as the toast text on
    /// success.
    fn write_save(&mut self, ok_msg: String) {
        let result = self.encode_save().and_then(|bytes| {
            storage::write(Path::new(SAVE_PATH), &bytes).map_err(|e| e.to_string())
        });
        match result {
            Ok(()) => {
                self.mark_saved();
                storage::ask_to_keep_saves();
                self.set_toast(ok_msg);
            }
            Err(e) => self.set_toast(format!("Save failed: {e}")),
        }
    }

    /// Serialise the game to `SAVE_PATH` (player-initiated save).
    pub fn save_game(&mut self) {
        self.write_save(format!("Game saved {}", Self::save_place("to")));
    }

    /// Autosave triggered when the season rolls over. It has its own slot, so
    /// the game turning a season can never quietly overwrite the save the
    /// player made on purpose.
    pub fn autosave(&mut self) {
        let path = SaveSlot::Auto.path();
        match self
            .encode_save()
            .and_then(|bytes| storage::write(&path, &bytes).map_err(|e| e.to_string()))
        {
            Ok(()) => {
                self.mark_saved();
                self.set_toast("Autosaved \u{2014} new season".to_string())
            }
            Err(e) => self.set_toast(format!("Autosave failed: {e}")),
        }
    }

    /// Returns true exactly once per season change, updating the stored season.
    /// Kept out of `tick()` so parallel tests never race on the save file.
    pub fn should_autosave(&mut self) -> bool {
        let season = self.clock.season();
        if season != self.last_autosave_season {
            self.last_autosave_season = season;
            true
        } else {
            false
        }
    }

    /// Write the game into `slot`, telling the player where it went.
    pub fn save_to_slot(&mut self, slot: SaveSlot) -> bool {
        self.save_to_slot_in(slot, std::path::Path::new("."))
    }

    /// As [`save_to_slot`](Self::save_to_slot), with the slots under `dir`.
    pub fn save_to_slot_in(&mut self, slot: SaveSlot, dir: &std::path::Path) -> bool {
        let path = slot.path_in(dir);
        match self
            .encode_save()
            .and_then(|bytes| storage::write(&path, &bytes).map_err(|e| e.to_string()))
        {
            Ok(()) => {
                self.mark_saved();
                storage::ask_to_keep_saves();
                self.set_toast(format!("Saved to {}", slot.label().to_lowercase()));
                true
            }
            Err(e) => {
                self.set_toast(format!("Save failed: {e}"));
                false
            }
        }
    }

    /// Restore the game from `slot`. Returns whether it worked, so a menu can
    /// stay open on a failure rather than dropping the player into the game
    /// they were already playing.
    pub fn load_from_slot(&mut self, slot: SaveSlot) -> bool {
        self.load_from_slot_in(slot, std::path::Path::new("."))
    }

    /// As [`load_from_slot`](Self::load_from_slot), with the slots under `dir`.
    pub fn load_from_slot_in(&mut self, slot: SaveSlot, dir: &std::path::Path) -> bool {
        let parsed = storage::read(&slot.path_in(dir))
            .map_err(|e| e.to_string())
            .and_then(|bytes| Self::decode_save(&bytes));
        match parsed {
            Ok(save) => {
                self.apply_snapshot(save);
                self.set_toast(format!("Loaded {}", slot.label().to_lowercase()));
                true
            }
            Err(e) => {
                self.set_toast(format!("Load failed: {e}"));
                false
            }
        }
    }

    /// Delete a slot's file. Missing is success — the slot is empty either way.
    pub fn delete_slot(&mut self, slot: SaveSlot) {
        self.delete_slot_in(slot, std::path::Path::new("."));
    }

    /// As [`delete_slot`](Self::delete_slot), with the slots under `dir`.
    pub fn delete_slot_in(&mut self, slot: SaveSlot, dir: &std::path::Path) {
        match storage::remove(&slot.path_in(dir)) {
            Ok(()) => self.set_toast(format!("Cleared {}", slot.label().to_lowercase())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => self.set_toast(format!("Couldn't clear the slot: {e}")),
        }
    }

    /// Read every slot's headline facts for the save/load menu. Each save is
    /// decoded but not applied, and the world is *not* regenerated, so this is
    /// cheap enough to call whenever the menu opens.
    pub fn slot_infos() -> Vec<SlotInfo> {
        Self::slot_infos_in(std::path::Path::new("."))
    }

    /// As [`slot_infos`](Self::slot_infos), reading the slots under `dir`.
    pub fn slot_infos_in(dir: &std::path::Path) -> Vec<SlotInfo> {
        SaveSlot::all()
            .into_iter()
            .map(|slot| SlotInfo {
                slot,
                state: match storage::read(&slot.path_in(dir)) {
                    Ok(bytes) => Some(Self::decode_save(&bytes).map(|s| Self::summarise(&s))),
                    Err(_) => None,
                },
            })
            .collect()
    }

    /// Boil a decoded save down to the line the menu shows.
    fn summarise(save: &SaveGame) -> SlotSummary {
        SlotSummary {
            year: save.clock.total_days() / DAYS_PER_YEAR + 1,
            month: save.clock.month(),
            day_of_month: save.clock.day_of_month(),
            season: save.clock.season(),
            map: save.map,
            wallet: save.wallet,
            apiaries: save.apiaries.len(),
            hives: save.apiaries.iter().map(|a| a.hives.len()).sum(),
            bees: save
                .apiaries
                .iter()
                .flat_map(|a| a.hives.iter())
                .map(|h| h.population())
                .sum(),
        }
    }

    /// Throw the current game away and start a fresh one on `map` from `seed`.
    ///
    /// Everything the player had is replaced, so a menu must ask first; nothing
    /// is written to disk, so their saves survive regardless.
    pub fn start_new_game(&mut self, seed: u32, map: MapKind) {
        let fresh = App::with_seed_map(seed, map);
        // Keep the things that describe this *session* rather than the game:
        // the window's running flag and how fast the player likes time to run.
        let running = self.running;
        let business_systems_enabled = self.business_systems_enabled;
        *self = fresh;
        self.running = running;
        self.business_systems_enabled = business_systems_enabled;
        self.set_toast(format!("New game \u{2014} seed {seed}"));
    }

    /// Restore the game from `SAVE_PATH`, if it exists and parses.
    pub fn load_game(&mut self) {
        let parsed = storage::read(Path::new(SAVE_PATH))
            .map_err(|e| e.to_string())
            .and_then(|bytes| Self::decode_save(&bytes));
        match parsed {
            Ok(save) => {
                self.apply_snapshot(save);
                self.set_toast(format!("Game loaded {}", Self::save_place("from")));
            }
            Err(e) => self.set_toast(format!("Load failed: {e}")),
        }
    }
    /// when it is warm enough, further scaled by the weather. At night (no
    /// light) or in the cold the colony stays home. Computed per apiary from
    /// that yard's own local weather.
    fn forage_factor(clock: &Clock, weather: &Weather) -> f32 {
        let light = clock.light();
        // Ramp willingness up quickly after dawn and hold it there, rather than
        // letting it trail the sun's height to noon: bees start working well
        // before the light peaks, then ease off again as it fades toward dusk.
        let daylight = (light / FORAGE_FULL_LIGHT).clamp(0.0, 1.0);
        let temp = weather.temperature(clock);
        let warmth = ((temp - FORAGE_COLD_CUTOFF) / (FORAGE_WARM_ENOUGH - FORAGE_COLD_CUTOFF))
            .clamp(0.0, 1.0);
        weather.sky.forage_factor() * daylight * warmth
    }

    /// The weather the UI should show: that of the apiary the player is
    /// currently viewing. There is always at least one apiary.
    pub fn weather(&self) -> &Weather {
        &self.apiaries[self.sel_apiary].weather
    }

    /// How long it takes to open one hive, go through it and close it up
    /// again — a third of a working day. This is the price of knowing anything,
    /// and the whole game is built on it being scarce.
    pub const INSPECT_TICKS: u64 = TICKS_PER_DAY / 3;

    /// Driving time to the next apiary, per map tile. Sites are at least
    /// `MIN_APIARY_DIST` apart, and the good country is a long way from the
    /// good roads, so a remote yard costs a chunk of the day before a single
    /// lid comes off.
    pub const TRAVEL_TICKS_PER_TILE: f32 = 9.0;

    /// Every colony in the operation, as `(apiary, hive)` indices, in dashboard
    /// order.
    pub fn colonies(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (ai, ap) in self.apiaries.iter().enumerate() {
            for hi in 0..ap.hives.len() {
                out.push((ai, hi));
            }
        }
        out
    }

    /// A short label for an apiary: its climate region, numbered when the
    /// operation has more than one yard in the same country.
    pub fn apiary_name(&self, ai: usize) -> String {
        let region = self.apiaries[ai].region();
        let same = self
            .apiaries
            .iter()
            .take(ai)
            .filter(|a| a.region() == region)
            .count();
        if same == 0
            && self
                .apiaries
                .iter()
                .filter(|a| a.region() == region)
                .count()
                == 1
        {
            region.name().to_string()
        } else {
            format!("{} {}", region.name(), same + 1)
        }
    }

    /// Working time to reach `ai` from wherever the truck is now. Zero when
    /// already standing in that yard — the reason to do all of a site's hives
    /// in one trip.
    pub fn travel_ticks(&self, ai: usize) -> u64 {
        let Some(from) = self.truck_at else {
            return 0;
        };
        if from == ai {
            return 0;
        }
        let (ax, ay) = self.apiaries[from].pos;
        let (bx, by) = self.apiaries[ai].pos;
        let d = (((bx - ax) as f32).powi(2) + ((by - ay) as f32).powi(2)).sqrt();
        (d * Self::TRAVEL_TICKS_PER_TILE).round() as u64
    }

    /// The full working-time cost of going and opening one colony: the drive
    /// plus the inspection itself.
    pub fn inspect_cost(&self, ai: usize) -> u64 {
        self.travel_ticks(ai) + Self::INSPECT_TICKS
    }

    /// Open a colony, record what is inside, and charge the time it took. The
    /// simulation runs while the player works — a day spent driving to the west
    /// coast is a day the Midlands hives are left to their own devices — so the
    /// cost is paid by advancing the world, not by deducting a counter.
    ///
    /// This is the whole job in one call, which means it blocks for however
    /// long the fast-forward takes. The terminal, which redraws between
    /// commands anyway, uses it as it stands; the graphical front-end splits it
    /// into [`Self::begin_inspection`] and [`Self::finish_inspection`] so it
    /// can run those ticks a few milliseconds at a time and keep drawing.
    pub fn inspect(&mut self, ai: usize, hi: usize) {
        let ticks = self.begin_inspection(ai, hi);
        // The world moves on while the beekeeper works.
        self.advance(ticks);
        self.finish_inspection(ai, hi);
    }

    /// Set off to inspect a colony: charge the working time, move the truck and
    /// note the job down. Returns how many ticks the caller must run before
    /// [`Self::finish_inspection`] — already capped the way [`Self::advance`]
    /// caps it, so the two routes through an inspection land on the same tick.
    /// Zero means there was no such colony and nothing was started.
    pub fn begin_inspection(&mut self, ai: usize, hi: usize) -> u64 {
        if self.apiaries.get(ai).is_none_or(|a| a.hives.len() <= hi) {
            return 0;
        }
        let travel = self.travel_ticks(ai);
        let cost = travel + Self::INSPECT_TICKS;
        self.truck_at = Some(ai);
        self.work_ticks += cost;
        self.pending_inspect = Some(PendingInspect {
            ai,
            hi,
            cost,
            travel,
        });
        cost.min(MAX_ADVANCE_TICKS)
    }

    /// Arrive, go through the hive and write down what was in it. A no-op
    /// unless [`Self::begin_inspection`] started this very job, so an
    /// inspection can never be had without paying the time for it first.
    pub fn finish_inspection(&mut self, ai: usize, hi: usize) {
        let Some(job) = self
            .pending_inspect
            .take()
            .filter(|j| j.ai == ai && j.hi == hi)
        else {
            return;
        };
        let tick = self.clock.tick;
        self.apiaries[ai].hives[hi].inspect(tick);

        let name = self.apiary_name(ai);
        let hours = job.cost as f32 / TICKS_PER_DAY as f32 * 24.0;
        if job.travel > 0 {
            self.set_toast(format!(
                "Drove to {name} and went through hive {} \u{2014} {hours:.1}h",
                hi + 1
            ));
        } else {
            self.set_toast(format!(
                "Went through {name} hive {} \u{2014} {hours:.1}h",
                hi + 1
            ));
        }
    }

    /// Run the simulation forward by `ticks`, as a block of working time. Capped
    /// so a pathological travel distance can't lock the UI up.
    fn advance(&mut self, ticks: u64) {
        let n = ticks.min(MAX_ADVANCE_TICKS);
        for _ in 0..n {
            self.tick();
        }
    }

    /// Inspect whichever colony the dashboard cursor is on.
    pub fn inspect_selected(&mut self) {
        let colonies = self.colonies();
        if let Some(&(ai, hi)) = colonies.get(self.op_sel) {
            self.inspect(ai, hi);
        }
    }

    /// Feed a colony sugar syrup, turning cash into stores on the comb.
    ///
    /// The one thing the player can actually *do* about a hive that is running
    /// short: money buys it the days it needs to reach the next flow, or to get
    /// through a winter it could not have stocked for on its own. It is also
    /// what makes an inspection worth the trip — knowing a colony is light is
    /// only useful if there is something to be done about it.
    pub fn feed_hive(&mut self, ai: usize, hi: usize) {
        if self.apiaries.get(ai).is_none_or(|a| a.hives.len() <= hi) {
            return;
        }
        if self.wallet < FEED_COST {
            self.set_toast(format!(
                "Not enough money \u{2014} syrup costs ${FEED_COST}"
            ));
            return;
        }
        let placed = self.apiaries[ai].hives[hi].feed_syrup(FEED_PACK);
        if placed == 0 {
            self.set_toast("Nowhere to put it \u{2014} the comb is full".to_string());
            return;
        }
        self.wallet -= FEED_COST;
        let fed = crate::units::honey_mass(placed as f32);
        self.apiaries[ai].hives[hi].note(MsgLevel::Notice, format!("Fed {fed} of syrup"));
        self.set_toast(format!("Fed {fed} of syrup for ${FEED_COST}"));
    }

    /// Put a pollen patty on a colony: cash turned into the protein its brood
    /// needs. Syrup can carry a colony through a nectar dearth, but only pollen
    /// lets it go on raising the bees that replace the ones dying off.
    pub fn feed_patty(&mut self, ai: usize, hi: usize) {
        if self.apiaries.get(ai).is_none_or(|a| a.hives.len() <= hi) {
            return;
        }
        if self.wallet < PATTY_COST {
            self.set_toast(format!(
                "Not enough money \u{2014} a pollen patty costs ${PATTY_COST}"
            ));
            return;
        }
        let placed = self.apiaries[ai].hives[hi].store(
            Resource::Pollen,
            PATTY_PACK,
            Some(crate::pollen::Source::Patty),
        );
        if placed == 0 {
            self.set_toast("Nowhere to put it \u{2014} the comb is full".to_string());
            return;
        }
        self.wallet -= PATTY_COST;
        let given = crate::units::pollen_mass(placed as f32);
        self.apiaries[ai].hives[hi]
            .note(MsgLevel::Notice, format!("Gave a pollen patty ({given})"));
        self.set_toast(format!("Pollen patty ({given}) for ${PATTY_COST}"));
    }

    /// Give a pollen patty to whichever colony the dashboard cursor is on.
    pub fn patty_selected(&mut self) {
        if let Some(&(ai, hi)) = self.colonies().get(self.op_sel) {
            self.feed_patty(ai, hi);
        }
    }

    /// Feed whichever colony the dashboard cursor is on.
    pub fn feed_selected(&mut self) {
        if let Some(&(ai, hi)) = self.colonies().get(self.op_sel) {
            self.feed_hive(ai, hi);
        }
    }

    /// Dashboard input: move the cursor, go and open a colony (`i`), feed it
    /// syrup (`f`) or a pollen patty (`p`), or drop into the hive interior for
    /// the one under the cursor.
    fn on_key_operation(&mut self, key: KeyEvent) {
        let n = self.colonies().len();
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.view = ViewMode::Overworld,
            KeyCode::Char('k') | KeyCode::Up => {
                self.op_sel = self.op_sel.saturating_sub(1);
            }
            KeyCode::Char('j') | KeyCode::Down => {
                if self.op_sel + 1 < n {
                    self.op_sel += 1;
                }
            }
            KeyCode::Char('i') => self.inspect_selected(),
            KeyCode::Char('f') => self.feed_selected(),
            KeyCode::Char('p') => self.patty_selected(),
            KeyCode::Enter => {
                if let Some(&(ai, hi)) = self.colonies().get(self.op_sel) {
                    self.sel_apiary = ai;
                    self.sel_hive = hi;
                    self.view = ViewMode::Hive;
                }
            }
            _ => {}
        }
    }

    /// Take the operation's closing totals for the day and roll the oldest out
    /// of the ledger.
    fn record_day(&mut self) {
        let honey: u64 = self
            .apiaries
            .iter()
            .map(|a| {
                let on_comb: u64 = a.hives.iter().map(|h| h.counts.crop() as u64).sum();
                on_comb + a.stores.honey as u64 + a.stores.packed_jars as u64 * HONEY_PER_JAR as u64
            })
            .sum();
        let hives = self.apiaries.iter().map(|a| a.hives.len()).sum();
        self.ledger.push(DayTotals {
            day: self.clock.total_days(),
            // Debt counts against the operation, so a player paying fees out of
            // arrears sees the improvement rather than a flat line.
            cash: self.wallet as i64 - self.arrears as i64,
            honey,
            hives,
        });
        if self.ledger.len() > LEDGER_DAYS {
            self.ledger.remove(0);
        }
    }

    /// Close off every colony's daily measurements, so a day's counters cover
    /// exactly one game-day's worth of ticks and the state beside them is that
    /// day's closing state. Called at the end of the day's last tick, after the
    /// hives have stepped. Diagnostic only (see [`crate::sim::stats`]):
    /// nothing in the simulation reads these counters.
    fn roll_hive_days(&mut self) {
        let cargo = self.moves.iter_mut().flat_map(|m| m.cargo_mut());
        for hive in self
            .apiaries
            .iter_mut()
            .flat_map(|ap| ap.hives.iter_mut())
            .chain(cargo)
        {
            hive.roll_day();
        }
    }

    /// Cash and honey earned per day over the ledger's window, and the span it
    /// covers. `None` until there are two days to compare.
    pub fn rates(&self) -> Option<(f32, f32, u64)> {
        let (first, last) = (self.ledger.first()?, self.ledger.last()?);
        let days = last.day.saturating_sub(first.day);
        if days == 0 {
            return None;
        }
        let cash = (last.cash - first.cash) as f32 / days as f32;
        let honey = (last.honey as f64 - first.honey as f64) as f32 / days as f32;
        Some((cash, honey, days))
    }

    /// Jars a day the operation's customers will currently take. Everything
    /// beyond this has to go to the bulk market.
    pub fn retail_demand(&self) -> f32 {
        RETAIL_BASE + self.retail
    }

    /// What the operation owes each season as it currently stands.
    pub fn season_fees(&self) -> u64 {
        let hives = self.hive_count() as u64;
        hives * HIVE_LEVY + self.apiaries.len() as u64 * SITE_FEE
    }

    /// Raise the season's fees on the whole operation: a levy on every hive and
    /// a site fee on every yard.
    ///
    /// This is what makes money matter. Nothing else in the game takes cash off
    /// the player once they are set up, so without a standing cost an operation
    /// could sit untouched forever and honey would be worth nothing — and with
    /// it, the choice of how much of the crop to take actually binds.
    ///
    /// What the wallet cannot cover is carried as [`App::arrears`] rather than
    /// written off, so a loss-making year follows the player into the next one.
    fn bill_season(&mut self) {
        let hives = self.hive_count();
        let yards = self.apiaries.len();
        let due = hives as u64 * HIVE_LEVY + yards as u64 * SITE_FEE + self.arrears;
        if due == 0 {
            return;
        }
        let paid = due.min(self.wallet);
        self.wallet -= paid;
        self.arrears = due - paid;
        let season = self.clock.season().name();
        if self.arrears > 0 {
            self.set_banner(
                MsgLevel::Alert,
                format!(
                    "{season} fees: paid ${paid} of ${due} \u{2014} ${} owing",
                    self.arrears
                ),
            );
        } else {
            self.set_toast(format!(
                "{season} fees: ${paid} for {hives} hives across {yards} yards"
            ));
        }
    }

    pub fn tick(&mut self) {
        self.clock.advance();
        // Fees fall due as each season turns.
        let season = self.clock.season();
        if season != self.last_billed_season {
            let was = std::mem::replace(&mut self.last_billed_season, season);
            self.tally_winter(was, season);
            self.bill_season();
        }
        // Once per simulated day, nudge market prices and trickle out jar sales.
        if self.clock.tick.is_multiple_of(TICKS_PER_DAY) {
            self.market.drift(&mut self.rng);
            self.sell_packed_jars();
            self.record_day();
        }
        self.world.regenerate(&self.clock);
        // The colony economy and the foraging simulation both run every tick
        // for *every* hive in *every* apiary, regardless of which view the
        // player is watching, so the whole world stays alive in the background.
        // Hives in the same apiary work the shared surrounding landscape, so
        // crowding one apiary depletes its own flowers (within-apiary
        // competition falls straight out of the shared `self.world`). Only the
        // extra hive-interior animation is view-gated to the one open hive.
        //
        // Each apiary rolls its *own* local weather from its climate region, so
        // its sky-derived forage factors are computed inside the loop. Fields
        // are indexed directly (rather than via `current_hive_mut`) so a hive
        // and `self.world` / `self.clock` / `self.rng` borrow as disjoint
        // fields alongside the apiary's own weather.
        let (sa, sh) = (self.sel_apiary, self.sel_hive);
        let interior_open = self.view == ViewMode::Hive;
        let mut sel_banner = None;
        let tick = self.clock.tick;
        for (ai, ap) in self.apiaries.iter_mut().enumerate() {
            let climate = ap.region().climate();
            // The yard's own ground height, so the lapse rate in
            // `Weather::temperature` is measured from the station up to this
            // apiary and not from sea level.
            let site_elev_m = self
                .world
                .get(ap.pos.0, ap.pos.1)
                .map(|t| t.elevation)
                .unwrap_or(climate.elev_m);
            ap.weather
                .update(&self.clock, &climate, site_elev_m, &mut self.rng);
            let ff = Self::forage_factor(&self.clock, &ap.weather);
            let temp = ap.weather.temperature(&self.clock);
            let flight = ap.weather.sky.flight_speed_factor();
            let scout = ap.weather.sky.scout_range_factor();
            let rain = ap.weather.sky.rain_kind();
            for (hi, hive) in ap.hives.iter_mut().enumerate() {
                hive.economy_step(&self.clock, temp, &mut self.rng);
                // A hive just moved forages less while its bees learn the
                // new site.
                let ff = if tick < hive.reorient_until {
                    ff * migration::REORIENT_FACTOR
                } else {
                    ff
                };
                // A fast-tier hive's foragers are stepped once every
                // `LOD_STEP` ticks, staggered so the yards don't all come due
                // on the same tick; a detailed one's every tick.
                let detailed = Self::detailed(
                    self.speed,
                    self.watched.as_deref(),
                    interior_open && ai == sa && hi == sh,
                    ai,
                );
                let phase = (ai as u64 * 7 + hi as u64) % LOD_STEP;
                if detailed || (tick + phase).is_multiple_of(LOD_STEP) {
                    let dt = hive.forage_gap(tick);
                    hive.forage_span(
                        &self.clock,
                        &mut self.world,
                        ff,
                        flight,
                        scout,
                        rain,
                        dt,
                        &mut self.rng,
                    );
                }
                if interior_open && ai == sa && hi == sh {
                    hive.interior_step(&self.clock, ff, &mut self.rng);
                }
                // Drain every hive's message queue each tick. Only the selected
                // hive's message is surfaced as a banner; draining the others
                // stops a backlog from bursting onto screen the instant their
                // hive is selected.
                let banner = hive.take_banner();
                if ai == sa && hi == sh {
                    sel_banner = banner;
                }
            }
        }
        // Surface the selected hive's colony message (if any) as a wall-clock
        // banner, so it lingers on screen regardless of sim speed.
        if let Some((level, msg)) = sel_banner {
            self.set_banner(level, msg);
        }
        self.step_moves();
        self.step_wild();
        self.collect_deadouts();
        if self.business_systems_enabled {
            self.step_keepers();
            self.step_breeding();
            self.step_instruments();
            self.step_staff();
            self.step_business();
        }
        if self.clock.tick.is_multiple_of(TICKS_PER_DAY) {
            self.roll_hive_days();
        }
    }

    /// Whether the hive at `(ai, hi)` is stepped in full this tick, or in the
    /// fast tier (ROADMAP §3).
    ///
    /// The hive open in the interior view always is. Otherwise, above 16× none
    /// are; at 16× and below, those in an apiary the front end has on screen
    /// close enough to see bees are, and the rest run fast. A front end that
    /// says nothing about what it shows gets every hive in full.
    pub fn hive_detailed(&self, ai: usize, hi: usize) -> bool {
        Self::detailed(
            self.speed,
            self.watched.as_deref(),
            self.view == ViewMode::Hive && ai == self.sel_apiary && hi == self.sel_hive,
            ai,
        )
    }

    fn detailed(speed: Speed, watched: Option<&[usize]>, open: bool, ai: usize) -> bool {
        open || (!speed.is_fast_forward() && watched.is_none_or(|w| w.contains(&ai)))
    }

    /// Open the winter's loss tally as winter begins, and file it as winter
    /// ends.
    fn tally_winter(&mut self, was: Season, now: Season) {
        if now == Season::Winter {
            let colonies = self
                .apiaries
                .iter()
                .flat_map(|ap| &ap.hives)
                .chain(self.moves.iter().flat_map(|m| m.cargo()))
                .chain(
                    self.workforce
                        .keepers
                        .iter()
                        .filter_map(|k| k.delivery.as_ref().map(|d| &d.hive)),
                )
                .filter(|h| !h.is_dead())
                .count() as u32;
            self.winter = Some(Winter {
                year: self.clock.total_days() / DAYS_PER_YEAR + 1,
                colonies,
                lost: 0,
            });
        } else if was == Season::Winter
            && let Some(w) = self.winter.take()
        {
            self.winters.push(w);
        }
    }

    /// Clear out any colony that has died, returning its woodenware to the yard.
    ///
    /// Losing a colony is the sharp end of the whole operation: a hive left
    /// short of stores through a dearth, or bled down by a bad winter, is gone
    /// and the player is down a producer until they split another. The boxes,
    /// lid, floor and drawn comb survive — a deadout is restocked far faster
    /// than bare woodenware is drawn out — so what a bad season costs is bees,
    /// not capital.
    fn collect_deadouts(&mut self) {
        for ai in 0..self.apiaries.len() {
            let mut hi = 0;
            while hi < self.apiaries[ai].hives.len() {
                if !self.apiaries[ai].hives[hi].is_dead() {
                    hi += 1;
                    continue;
                }
                let (boxes, lid, floor) = self.apiaries[ai].hives[hi].woodenware();
                self.apiaries[ai].hives.remove(hi);
                if let Some(w) = &mut self.winter {
                    w.lost += 1;
                }
                let stores = &mut self.apiaries[ai].stores;
                for (deep, mat) in boxes {
                    let slot = if deep {
                        &mut stores.boxes[mat.tier()]
                    } else {
                        &mut stores.half_boxes[mat.tier()]
                    };
                    *slot = slot.saturating_add(1);
                }
                stores.lids[lid.tier()] = stores.lids[lid.tier()].saturating_add(1);
                stores.floors[floor.tier()] = stores.floors[floor.tier()].saturating_add(1);

                let name = self.apiary_name(ai);
                self.set_banner(
                    MsgLevel::Alert,
                    format!(
                        "A colony has died out at {name} \u{2014} its gear is back in the yard"
                    ),
                );
                // Selections point at positions in this list, so pull them back
                // in step rather than leaving them dangling past the end.
                if self.sel_apiary == ai && self.sel_hive > hi {
                    self.sel_hive -= 1;
                }
            }
        }
        self.clamp_selection();
    }

    /// Pull the hive selection back inside the selected apiary after hives
    /// have left it, and out of the hive view if none are left.
    fn clamp_selection(&mut self) {
        let hives = self
            .apiaries
            .get(self.sel_apiary)
            .map_or(0, |a| a.hives.len());
        self.sel_hive = self.sel_hive.min(hives.saturating_sub(1));
        if hives == 0 && self.view == ViewMode::Hive {
            self.view = ViewMode::Apiary;
        }
    }

    /// Every colony the operation has: in a yard or on the road.
    pub fn hive_count(&self) -> usize {
        self.apiaries.iter().map(|a| a.hives.len()).sum::<usize>()
            + self.moves.iter().map(|m| m.cargo().len()).sum::<usize>()
            + self
                .workforce
                .keepers
                .iter()
                .filter(|k| k.delivery.is_some())
                .count()
    }

    /// What a move would cost and when it would leave and arrive, or why it
    /// can't be booked: no vehicle, no other yard, too many hives, no room.
    pub fn move_precheck(
        &self,
        from: usize,
        hives: &[usize],
        vehicle: usize,
        to: usize,
    ) -> Result<MoveEstimate, String> {
        if self.vehicles.is_empty() {
            return Err("Buy a ute or truck in the shop to move hives".into());
        }
        if self.apiaries.len() < 2 {
            return Err("You need a second apiary to move hives to".into());
        }
        let Some(&v) = self.vehicles.get(vehicle) else {
            return Err("Choose a vehicle".into());
        };
        if self.moves.iter().any(|m| m.vehicle == vehicle) {
            return Err(format!("The {} is already booked", v.name().to_lowercase()));
        }
        if to == from || to >= self.apiaries.len() || from >= self.apiaries.len() {
            return Err("Choose another apiary to move to".into());
        }
        if hives.is_empty() {
            return Err("Tick the hives to move".into());
        }
        if hives.len() > v.capacity() {
            return Err(format!(
                "A {} carries {} hives",
                v.name().to_lowercase(),
                v.capacity()
            ));
        }
        let yard = &self.apiaries[from].hives;
        if hives
            .iter()
            .any(|&h| yard.get(h).is_none_or(|h| h.bound_for.is_some()))
        {
            return Err("A hive is already booked on another move".into());
        }
        let room = self.apiaries[to].room();
        if hives.len() > room {
            return Err(format!(
                "Only room for {room} more at {}",
                self.apiary_name(to)
            ));
        }
        let km = migration::road_km(self.apiaries[from].pos, self.apiaries[to].pos);
        let cost = migration::trip_cost(v, km);
        if self.wallet < cost {
            return Err(format!("Not enough money for the fuel (need ${cost})"));
        }
        let depart = if self.clock.is_evening() {
            self.clock.tick
        } else {
            self.clock.next_dusk()
        };
        let arrive = migration::arrival(&self.clock, depart, v, hives.len(), km);
        Ok(MoveEstimate {
            km,
            cost,
            depart,
            arrive,
        })
    }

    /// Book hives `hives` of apiary `from` onto vehicle `vehicle` to move to
    /// apiary `to` tonight. Their places in the new yard are held from now.
    pub fn book_move(
        &mut self,
        from: usize,
        hives: &[usize],
        vehicle: usize,
        to: usize,
    ) -> Result<u32, String> {
        let est = self.move_precheck(from, hives, vehicle, to)?;
        let mut hives = hives.to_vec();
        hives.sort_unstable();
        hives.dedup();
        let id = self.next_move_id;
        self.next_move_id += 1;
        for &h in &hives {
            self.apiaries[from].hives[h].bound_for = Some(id);
        }
        self.apiaries[to].inbound += hives.len();
        self.moves.push(Move {
            id,
            vehicle,
            from,
            to,
            hives: hives.len(),
            km: est.km,
            stage: Stage::Booked,
        });
        self.set_toast(format!(
            "{} hive{} booked to move to {} tonight",
            hives.len(),
            if hives.len() == 1 { "" } else { "s" },
            self.apiary_name(to)
        ));
        Ok(id)
    }

    /// Call off a move that hasn't left yet. Returns whether there was one.
    pub fn cancel_move(&mut self, id: u32) -> bool {
        let Some(i) = self.moves.iter().position(|m| m.id == id && !m.on_road()) else {
            return false;
        };
        self.drop_booking(i);
        true
    }

    /// Remove booked move `i`, untagging its hives and freeing its slots.
    fn drop_booking(&mut self, i: usize) {
        let mv = self.moves.remove(i);
        for h in &mut self.apiaries[mv.from].hives {
            if h.bound_for == Some(mv.id) {
                h.bound_for = None;
            }
        }
        let to = &mut self.apiaries[mv.to];
        to.inbound = to.inbound.saturating_sub(mv.hives);
    }

    /// Send booked moves off at dusk, bring the ones on the road in at their
    /// arrival, and keep the colonies aboard alive in between.
    fn step_moves(&mut self) {
        let now = self.clock.tick;
        let evening = self.clock.is_evening();
        let mut i = 0;
        while i < self.moves.len() {
            let gone = match self.moves[i].stage {
                Stage::Booked => evening && self.depart(i),
                Stage::OnRoad { arrive, .. } => {
                    now >= arrive && {
                        self.arrive(i);
                        true
                    }
                }
            };
            if !gone {
                i += 1;
            }
        }
        for mv in &mut self.moves {
            let Stage::OnRoad { cargo, .. } = &mut mv.stage else {
                continue;
            };
            let temp = self.apiaries[mv.to].weather.temperature(&self.clock);
            for hive in cargo {
                hive.economy_step(&self.clock, temp, &mut self.rng);
                let _ = hive.take_banner();
            }
        }
    }

    /// Close up and load move `i`'s hives. Returns whether the move was
    /// dropped instead (nothing left to carry, or no money for the fuel).
    fn depart(&mut self, i: usize) -> bool {
        let (id, from, to, km) = {
            let m = &self.moves[i];
            (m.id, m.from, m.to, m.km)
        };
        let v = self.vehicles[self.moves[i].vehicle];
        let cost = migration::trip_cost(v, km);
        if self.wallet < cost {
            self.drop_booking(i);
            self.set_banner(
                MsgLevel::Alert,
                format!(
                    "The move to {} is off: not enough money for the fuel (${cost})",
                    self.apiary_name(to)
                ),
            );
            return true;
        }
        let now = self.clock.tick;
        let mut cargo = Vec::new();
        let mut lost = 0;
        let mut hi = self.apiaries[from].hives.len();
        while hi > 0 {
            hi -= 1;
            if self.apiaries[from].hives[hi].bound_for != Some(id) {
                continue;
            }
            let mut hive = self.apiaries[from].hives.remove(hi);
            lost += hive.close_up(now);
            cargo.push(hive);
            if self.sel_apiary == from {
                if self.sel_hive == hi && self.view == ViewMode::Hive {
                    self.view = ViewMode::Apiary;
                }
                if self.sel_hive > hi {
                    self.sel_hive -= 1;
                }
            }
        }
        self.clamp_selection();
        cargo.reverse();
        let booked = self.moves[i].hives;
        let ap = &mut self.apiaries[to];
        ap.inbound = ap.inbound.saturating_sub(booked - cargo.len().min(booked));
        if cargo.is_empty() {
            self.moves.remove(i);
            return true;
        }
        self.wallet -= cost;
        let n = cargo.len();
        let arrive = migration::arrival(&self.clock, now, v, n, km);
        self.moves[i].stage = Stage::OnRoad {
            left: now,
            arrive,
            cargo,
        };
        self.set_toast(format!(
            "The {} is away to {} with {n} hive{} (${cost} fuel){}",
            v.name().to_lowercase(),
            self.apiary_name(to),
            if n == 1 { "" } else { "s" },
            if lost > 0 {
                format!(" \u{2014} {lost} foragers were still out")
            } else {
                String::new()
            }
        ));
        false
    }

    /// Set move `i`'s hives down in their new yard and open them up.
    fn arrive(&mut self, i: usize) {
        let mv = self.moves.remove(i);
        let Stage::OnRoad { cargo, .. } = mv.stage else {
            return;
        };
        let now = self.clock.tick;
        let pos = self.apiaries[mv.to].pos;
        let water = self.world.nearest_water(pos);
        let n = cargo.len();
        let ap = &mut self.apiaries[mv.to];
        ap.inbound = ap.inbound.saturating_sub(n);
        for mut hive in cargo {
            hive.relocate(pos, water, now, now + TICKS_PER_DAY);
            ap.hives.push(hive);
        }
        self.set_toast(format!(
            "{n} hive{} opened up at {} after the night's drive",
            if n == 1 { "" } else { "s" },
            self.apiary_name(mv.to)
        ));
    }

    /// Buy a vehicle for moving hives.
    fn buy_vehicle(&mut self, v: Vehicle) {
        let cost = v.cost();
        if self.wallet < cost {
            self.set_toast(format!("Not enough money (need ${cost})"));
            return;
        }
        self.wallet -= cost;
        self.vehicles.push(v);
        self.set_toast(format!("Bought a {} for ${cost}", v.name().to_lowercase()));
    }

    fn move_cursor(&mut self, dx: i32, dy: i32) {
        // When zoomed out, one screen cell covers several hexes, so step the
        // cursor by a whole cell's worth per press — otherwise it moves within
        // the same visible cell and appears not to move at all. Columns are
        // narrower than rows are tall, so the two axes step differently.
        #[cfg(feature = "tui")]
        let (step_x, step_y) = crate::ui::overworld::zoom_step(self.zoom);
        #[cfg(not(feature = "tui"))]
        let (step_x, step_y) = (1, 1);
        self.cursor.0 = (self.cursor.0 + dx * step_x).clamp(0, self.world.w - 1);
        self.cursor.1 = (self.cursor.1 + dy * step_y).clamp(0, self.world.h - 1);
    }

    /// Pause the sim, or resume it at the speed it was running before. Public so
    /// both front-ends share the one implementation (and so the GUI restores the
    /// pre-pause speed rather than always dropping back to 1×).
    pub fn toggle_pause(&mut self) {
        if self.speed == Speed::Paused {
            self.speed = self.last_speed;
        } else {
            self.last_speed = self.speed;
            self.speed = Speed::Paused;
        }
    }

    fn on_key_overworld(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit_prompt = true,
            KeyCode::Left | KeyCode::Char('h') => self.move_cursor(-1, 0),
            KeyCode::Right | KeyCode::Char('l') => self.move_cursor(1, 0),
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(0, -1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(0, 1),
            KeyCode::Char('+') | KeyCode::Char('=') => {
                #[cfg(feature = "tui")]
                let max = crate::ui::overworld::ZOOM_MAX;
                #[cfg(not(feature = "tui"))]
                let max = u16::MAX;
                self.zoom = (self.zoom + 1).min(max)
            }
            KeyCode::Char('-') | KeyCode::Char('_') => self.zoom = self.zoom.saturating_sub(1),
            KeyCode::Enter => {
                let blossom = self.world.flowers(self.cursor.0, self.cursor.1).is_some();
                if let Some(ai) = self.apiary_at(self.cursor) {
                    // Open the zoomed-in apiary yard.
                    self.sel_apiary = ai;
                    self.sel_hive = self
                        .sel_hive
                        .min(self.apiaries[ai].hives.len().saturating_sub(1));
                    self.view = ViewMode::Apiary;
                } else if self.world.explored(self.cursor.0, self.cursor.1)
                    && self
                        .world
                        .get(self.cursor.0, self.cursor.1)
                        .is_some_and(|t| {
                            blossom
                                || matches!(
                                    t.terrain,
                                    Terrain::Forest
                                        | Terrain::Meadow
                                        | Terrain::Grass
                                        | Terrain::Town
                                )
                        })
                {
                    self.resource_tile = Some(self.cursor);
                    self.view = ViewMode::Resource;
                }
            }
            KeyCode::Char('s') => self.settings_mode = true,
            KeyCode::Char('a') => self.buy_apiary(),
            _ => {}
        }
    }

    /// Buy and place a fresh apiary on the cursor's map tile. Validates the
    /// wallet, that the tile is dry ground (see [`apiary_can_stand_on`]), and
    /// that it sits clear of every existing apiary, then deducts the cost,
    /// houses a nursery-fed nucleus in a pine kit and selects the new yard.
    pub fn buy_apiary(&mut self) {
        let pos = self.cursor;
        if self.apiary_at(pos).is_some() {
            self.set_toast("An apiary already stands here");
            return;
        }
        let land_ok = self
            .world
            .get(pos.0, pos.1)
            .map(|t| apiary_can_stand_on(t.terrain))
            .unwrap_or(false);
        if !land_ok {
            self.set_toast("A hive needs dry ground \u{2014} this tile is open water");
            return;
        }
        let too_close = self
            .apiaries
            .iter()
            .any(|a| hex::distance(a.pos, pos) < MIN_APIARY_DIST);
        if too_close {
            self.set_toast(format!(
                "Too close to another apiary \u{2014} keep {MIN_APIARY_DIST} tiles clear"
            ));
            return;
        }
        if self.wallet < APIARY_COST {
            self.set_toast(format!(
                "An apiary costs ${APIARY_COST} \u{2014} not enough money"
            ));
            return;
        }
        self.wallet -= APIARY_COST;
        let mut hive = Hive::new_nucleus(pos, self.clock.tick, &mut self.rng);
        hive.water_source = self.world.nearest_water(pos);
        self.apiaries.push(Apiary::with_hive(hive));
        // Clear the fog around the new home so its bees have somewhere to forage.
        for (x, y) in hex::disc(pos.0, pos.1, 5) {
            self.world.reveal(x, y);
        }
        self.sel_apiary = self.apiaries.len() - 1;
        self.sel_hive = 0;
        self.set_toast(format!(
            "Apiary placed for ${APIARY_COST}: site, pine kit and nursery-fed nucleus"
        ));
    }
    /// Handle a key while looking at the zoomed-in apiary yard: select among the
    /// hives, dive into one, add a hive, or step back out to the overworld.
    fn on_key_apiary(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.view = ViewMode::Overworld,
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Up | KeyCode::Char('k') => {
                self.select_hive_dir(-1)
            }
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Down | KeyCode::Char('j') => {
                self.select_hive_dir(1)
            }
            KeyCode::Tab | KeyCode::BackTab => self.select_hive_dir(1),
            KeyCode::Enter => {
                if !self.apiaries[self.sel_apiary].hives.is_empty() {
                    self.view = ViewMode::Hive;
                    self.current_hive_mut().reset_interior_anim();
                }
            }
            KeyCode::Char('n') => self.add_hive_to_current_apiary(),
            KeyCode::Char('x') => self.open_split(),
            KeyCode::Char('s') => self.settings_mode = true,
            _ => {}
        }
    }

    /// The index of the apiary standing on `pos`, if any. Each apiary owns a map
    /// tile (`Apiary::pos`), so this resolves which yard icon the cursor is over.
    pub fn apiary_at(&self, pos: (i32, i32)) -> Option<usize> {
        self.apiaries.iter().position(|a| a.pos == pos)
    }

    /// Whether a new apiary could be bought onto the cursor tile: dry ground
    /// (see [`apiary_can_stand_on`]), empty of any apiary, and clear of every
    /// existing yard. Ignores the wallet so the panel can advertise the price
    /// even when the player is short.
    ///
    /// Shares its terrain rule with [`App::buy_apiary`] rather than carrying a
    /// second copy. The two used to hold the same `matches!` arm written out
    /// twice, which is exactly the shape S13's `want_tree` invariant warns
    /// about: two copies of a rule that must agree, and nothing making them.
    pub fn can_place_apiary_here(&self) -> bool {
        let pos = self.cursor;
        if self.apiary_at(pos).is_some() {
            return false;
        }
        let land_ok = self
            .world
            .get(pos.0, pos.1)
            .map(|t| apiary_can_stand_on(t.terrain))
            .unwrap_or(false);
        if !land_ok {
            return false;
        }
        !self
            .apiaries
            .iter()
            .any(|a| hex::distance(a.pos, pos) < MIN_APIARY_DIST)
    }

    /// Move the hive selection within the current apiary by `delta`, wrapping.
    fn select_hive_dir(&mut self, delta: i32) {
        let n = self.apiaries[self.sel_apiary].hives.len() as i32;
        if n == 0 {
            return;
        }
        self.sel_hive = ((self.sel_hive as i32 + delta).rem_euclid(n)) as usize;
    }
    /// Drop a new hive into the selected apiary's next free yard slot. A
    /// sandbox convenience for now (free, keyboard-driven) so several hives can
    /// be watched competing immediately; the purchase economy lands in Phase 2.
    fn add_hive_to_current_apiary(&mut self) {
        let a = self.sel_apiary;
        if self.apiaries[a].next_slot_offset().is_none() {
            self.set_toast(format!(
                "Apiary is full ({} hives max)",
                crate::sim::MAX_HIVES_PER_APIARY
            ));
            return;
        }
        let pos = self.apiaries[a].pos;
        let mut hive = Hive::new(pos, self.clock.tick, &mut self.rng);
        hive.water_source = self.world.nearest_water(pos);
        self.apiaries[a].hives.push(hive);
        self.sel_hive = self.apiaries[a].hives.len() - 1;
        let n = self.apiaries[a].hives.len();
        self.set_toast(format!("New hive added \u{2014} {n} in this apiary"));
    }

    /// Open the split overlay for the selected hive, after checking there's room
    /// for another hive and the apiary stocks the woodenware a nucleus needs (a
    /// spare box, lid and floor). Refuses with a hint otherwise.
    fn open_split(&mut self) {
        let a = self.sel_apiary;
        if self.apiaries[a].hives.is_empty() {
            return;
        }
        if self.apiaries[a].is_full() {
            self.set_toast(format!(
                "Apiary is full ({} hives max) \u{2014} no room to split",
                crate::sim::MAX_HIVES_PER_APIARY
            ));
            return;
        }
        let stores = &self.apiaries[a].stores;
        let have_all = stores.boxes.iter().any(|&n| n > 0)
            && stores.lids.iter().any(|&n| n > 0)
            && stores.floors.iter().any(|&n| n > 0);
        if !have_all {
            self.set_toast("Split needs a spare box, lid and floor \u{2014} press $ to buy");
            return;
        }
        self.split_mode = true;
        self.split_on_nuc = false;
        self.split_nuc_cursor = 0;
        self.split_held = None;
        self.split_take.clear();
        self.split_buy_queen = false;
        // Point the inspection cursor at the first takeable frame so the split
        // view (which reuses the hive-inspection renderer) opens on it.
        if let Some(&fi) = self.current_hive().splittable_frames().first() {
            self.current_hive_mut().selected_frame = fi;
        }
    }

    /// Handle input while the split-a-hive overlay is open. The parent hive and
    /// the new nucleus navigate as one continuous grid — the normal arrows move
    /// the cursor within a box, and stepping off a box's inner edge crosses into
    /// the other box. Frames move with the same pick-up/drop as the hive view
    /// (`m`), carried across the parent/nucleus boundary to populate the nuc.
    fn on_key_split(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('x') => {
                if self.split_held.take().is_some() {
                    self.set_toast("Put the frame down");
                } else {
                    self.split_mode = false;
                }
            }
            KeyCode::Left | KeyCode::Char('h') => self.split_move(-1, 0),
            KeyCode::Right | KeyCode::Char('l') => self.split_move(1, 0),
            KeyCode::Up | KeyCode::Char('k') => self.split_move(0, 1),
            KeyCode::Down | KeyCode::Char('j') => self.split_move(0, -1),
            KeyCode::Char('m') | KeyCode::Char(' ') => self.split_pick_or_drop(),
            KeyCode::Char('Q') => {
                if self.wallet >= QUEEN_COST {
                    self.split_buy_queen = !self.split_buy_queen;
                } else {
                    self.set_toast(format!(
                        "A queen costs ${QUEEN_COST} \u{2014} not enough money"
                    ));
                }
            }
            KeyCode::Enter => self.do_split(),
            _ => {}
        }
    }

    /// The highest nucleus slot the cursor may rest on: the last filled slot, or
    /// the first empty slot when there's still room (so a carried frame has a
    /// landing spot), capped at one boxful.
    fn split_nuc_max(&self) -> usize {
        let fpb = crate::sim::interior::FRAMES_PER_BOX;
        self.split_take.len().min(fpb - 1)
    }

    /// Move the split cursor by one step, crossing between the parent hive and
    /// the nucleus at their shared inner edge.
    fn split_move(&mut self, dx: i32, dy: i32) {
        let fpb = crate::sim::interior::FRAMES_PER_BOX;
        if self.split_on_nuc {
            match (dx, dy) {
                (-1, 0) => {
                    if self.split_nuc_cursor > 0 {
                        self.split_nuc_cursor -= 1;
                    } else {
                        // Off the nucleus' left edge → back onto the parent's
                        // rightmost frame in its current box.
                        self.split_on_nuc = false;
                        let box_i = self.current_hive().selected_frame / fpb;
                        let last = self.current_hive().frames.len().saturating_sub(1);
                        self.current_hive_mut().selected_frame = (box_i * fpb + fpb - 1).min(last);
                    }
                }
                (1, 0) => {
                    self.split_nuc_cursor = (self.split_nuc_cursor + 1).min(self.split_nuc_max())
                }
                _ => {}
            }
        } else {
            let pos = self.current_hive().selected_frame % fpb;
            if dx > 0 && pos == fpb - 1 {
                // Off the parent's right edge → onto the nucleus.
                self.split_on_nuc = true;
                self.split_nuc_cursor = self.split_nuc_cursor.min(self.split_nuc_max());
            } else {
                self.current_hive_mut().select_frame_dir(dx, dy);
            }
        }
    }

    /// Pick up the frame under the split cursor, or — if one is already held —
    /// drop it here: parent→nucleus stages a frame for the split, nucleus→parent
    /// returns it, and nucleus→nucleus reorders. Same feel as the hive view's
    /// move-frame, but it carries frames across the two boxes.
    fn split_pick_or_drop(&mut self) {
        let fpb = crate::sim::interior::FRAMES_PER_BOX;
        match self.split_held {
            None => {
                if self.split_on_nuc {
                    if self.split_nuc_cursor < self.split_take.len() {
                        self.split_held = Some(SplitHeld::Nuc(self.split_nuc_cursor));
                        self.set_toast("Frame picked up \u{2014} drop on the parent to return it");
                    } else {
                        self.set_toast("Empty slot \u{2014} nothing to pick up");
                    }
                } else {
                    let fi = self.current_hive().selected_frame;
                    if self.split_take.contains(&fi) {
                        self.set_toast("That frame is already staged in the nucleus");
                    } else if self.current_hive().splittable_frames().contains(&fi) {
                        self.split_held = Some(SplitHeld::Parent(fi));
                        self.set_toast("Frame picked up \u{2014} carry it to the nucleus, press m");
                    } else {
                        self.set_toast("That frame can't be moved (brood, queen or bare)");
                    }
                }
            }
            Some(SplitHeld::Parent(src)) => {
                if self.split_on_nuc {
                    if self.split_take.len() >= fpb {
                        self.set_toast("A nucleus holds one box \u{2014} 8 frames at most");
                    } else {
                        let at = self.split_nuc_cursor.min(self.split_take.len());
                        self.split_take.insert(at, src);
                        self.split_nuc_cursor = at;
                        self.split_held = None;
                        self.set_toast("Frame moved into the nucleus");
                    }
                } else {
                    // Dropped back on the parent: cancel the pickup.
                    self.split_held = None;
                    self.set_toast("Frame move cancelled");
                }
            }
            Some(SplitHeld::Nuc(src_slot)) => {
                if self.split_on_nuc {
                    // Reorder within the nucleus.
                    if src_slot < self.split_take.len() {
                        let frame = self.split_take.remove(src_slot);
                        let at = self.split_nuc_cursor.min(self.split_take.len());
                        self.split_take.insert(at, frame);
                        self.split_nuc_cursor = at;
                    }
                    self.split_held = None;
                } else {
                    // Returned to the parent: drop it from the split.
                    if src_slot < self.split_take.len() {
                        self.split_take.remove(src_slot);
                    }
                    self.split_held = None;
                    self.split_nuc_cursor = self.split_nuc_cursor.min(self.split_nuc_max());
                    self.set_toast("Frame returned to the parent");
                }
            }
        }
    }

    /// Perform the split the overlay has been configuring: consume a box, lid
    /// and floor (lowest tier in stock) from the apiary, optionally buy a queen,
    /// then move half the parent's bees and the chosen frames into a fresh
    /// nucleus placed in the next free yard slot and select it.
    fn do_split(&mut self) {
        let take = std::mem::take(&mut self.split_take);
        self.split_mode = false;
        match self.perform_split(&take, self.split_buy_queen) {
            Ok(true) => self.set_toast("Split off a new hive with a bought laying queen"),
            Ok(false) => self.set_toast(
                "Split off a queenless nucleus \u{2014} a queen comes in ~half a season",
            ),
            Err(e) => self.set_toast(e),
        }
    }

    /// Whether the selected apiary can currently split off a nucleus: it has a
    /// hive to split, room for another, and a spare box, lid and floor in
    /// stores. Returns a player-facing reason when it can't, so both the split
    /// overlay and the GUI can gate the action and explain why.
    pub fn split_precheck(&self) -> Result<(), &'static str> {
        let a = self.sel_apiary;
        if self.apiaries[a].hives.is_empty() {
            return Err("No hive here to split");
        }
        if self.apiaries[a].is_full() {
            return Err("Apiary is full \u{2014} no room to split");
        }
        let s = &self.apiaries[a].stores;
        let have_all = s.boxes.iter().any(|&n| n > 0)
            && s.lids.iter().any(|&n| n > 0)
            && s.floors.iter().any(|&n| n > 0);
        if !have_all {
            return Err(
                "Split needs a spare box, lid and floor \u{2014} buy a hive kit at the shop",
            );
        }
        Ok(())
    }

    /// Split the selected hive into a fresh nucleus in the next free yard slot:
    /// consume the cheapest spare box, lid and floor from the apiary, optionally
    /// buy the nucleus a laying queen, move half the parent's bees and the
    /// chosen `take` frames across, and select the new hive. Returns whether a
    /// queen was actually bought, or a player-facing error when the split can't
    /// proceed. Shared by the TUI split overlay and the GUI split window.
    pub fn perform_split(
        &mut self,
        take: &[usize],
        buy_queen_requested: bool,
    ) -> Result<bool, &'static str> {
        let slots: Vec<Option<usize>> = take.iter().map(|&fi| Some(fi)).collect();
        self.perform_split_slots(&slots, buy_queen_requested.then_some(QueenGrade::Standard))
    }

    /// [`perform_split`](Self::perform_split) with each parent frame hung in a
    /// chosen slot of the nucleus box: `slots[i]` is the parent frame for
    /// nucleus slot `i`, or `None` to leave it as foundation.
    ///
    /// `queen` is the grade of queen to buy for the nucleus, if any; without
    /// one (or the money for it) the nucleus rears a daughter of the parent's.
    pub fn perform_split_slots(
        &mut self,
        slots: &[Option<usize>],
        queen: Option<QueenGrade>,
    ) -> Result<bool, &'static str> {
        let a = self.sel_apiary;
        if self.apiaries[a].next_slot_offset().is_none() {
            return Err("Apiary is full \u{2014} no room to split");
        }
        let Some(kit) = self.take_hive_woodenware(a) else {
            return Err("Split needs a spare box, lid and floor");
        };
        let buy_queen = queen.filter(|g| self.wallet >= g.cost());
        if let Some(grade) = buy_queen {
            self.wallet -= grade.cost();
        }

        // The split's bees rejoin the apiary on its own tile so the whole yard
        // clusters in one place on the overworld; the yard view still lays the
        // hives out side by side by their slot index, not their map position.
        let pos = self.apiaries[a].pos;
        let now = self.clock.tick;
        let parent = self.sel_hive;
        let mut child = self.apiaries[a].hives[parent].split_into_slots(pos, now, slots);
        if let Some(grade) = buy_queen {
            child.requeen(Queen::bought(grade, self.rng.random(), now));
        }
        self.hive_new_colony(a, child, kit);
        Ok(buy_queen.is_some())
    }

    /// Buy a queen of `grade` and introduce her to the selected hive, replacing
    /// whatever queen it has (or ending its queenless spell). Returns a
    /// player-facing reason when it can't be done.
    pub fn buy_queen(&mut self, grade: QueenGrade) -> Result<(), &'static str> {
        let (a, h) = (self.sel_apiary, self.sel_hive);
        if self
            .apiaries
            .get(a)
            .and_then(|ap| ap.hives.get(h))
            .is_none()
        {
            return Err("No hive selected");
        }
        if self.wallet < grade.cost() {
            return Err("Not enough money for a queen");
        }
        self.wallet -= grade.cost();
        let queen = Queen::bought(grade, self.rng.random(), self.clock.tick);
        self.apiaries[a].hives[h].requeen(queen);
        Ok(())
    }

    /// Whether the selected apiary can take a bought nucleus colony right now:
    /// room in the yard, a spare box, lid and floor to hive it in, and the
    /// money. Returns a player-facing reason when it can't, so the shop can
    /// grey the row out and say why.
    pub fn nuc_precheck(&self) -> Result<(), &'static str> {
        let a = self.sel_apiary;
        if self.apiaries[a].is_full() {
            return Err("apiary is full");
        }
        let s = &self.apiaries[a].stores;
        let have_all = s.boxes.iter().any(|&n| n > 0)
            && s.lids.iter().any(|&n| n > 0)
            && s.floors.iter().any(|&n| n > 0);
        if !have_all {
            return Err("needs a box, lid and floor \u{2014} buy a hive kit");
        }
        if self.wallet < NUC_COST {
            return Err("not enough money");
        }
        Ok(())
    }

    /// Buy a nucleus colony and hive it into the selected apiary's next free
    /// yard slot, on the cheapest spare box, lid and floor in its stores — the
    /// way to add a colony without weakening one already in the yard.
    fn buy_nuc(&mut self) {
        if self.wallet < NUC_COST {
            self.set_toast(format!("Not enough money (need ${NUC_COST})"));
            return;
        }
        if let Err(why) = self.nuc_precheck() {
            self.set_toast(format!("Can't take a nucleus colony: {why}"));
            return;
        }
        let a = self.sel_apiary;
        let Some(kit) = self.take_hive_woodenware(a) else {
            return;
        };
        self.wallet -= NUC_COST;
        let hive = Hive::new_nucleus(self.apiaries[a].pos, self.clock.tick, &mut self.rng);
        self.hive_new_colony(a, hive, kit);
        let n = self.apiaries[a].hives.len();
        self.set_toast(format!(
            "Hived a nucleus colony \u{2014} {NUC_FRAMES} frames and a laying queen \u{2014} \
             with nursery syrup/pollen for ${NUC_COST} (hive {n})"
        ));
    }

    /// Take the cheapest spare box, lid and floor out of apiary `a`'s stores to
    /// house a new colony, returning their tiers, or `None` (taking nothing)
    /// when any of the three is out of stock.
    fn take_hive_woodenware(&mut self, a: usize) -> Option<(usize, usize, usize)> {
        let (bt, lt, ft) = self.spare_woodenware(a)?;
        let stores = &mut self.apiaries[a].stores;
        stores.boxes[bt] -= 1;
        stores.lids[lt] -= 1;
        stores.floors[ft] -= 1;
        Some((bt, lt, ft))
    }

    /// The tiers of the box, lid and floor a new colony in apiary `a` would be
    /// hived in (the cheapest of each in its stores), or `None` when any of the
    /// three is out of stock. Nothing is taken.
    pub fn spare_woodenware(&self, a: usize) -> Option<(usize, usize, usize)> {
        let stores = &self.apiaries[a].stores;
        Some((
            Self::lowest_tier(&stores.boxes)?,
            Self::lowest_tier(&stores.lids)?,
            Self::lowest_tier(&stores.floors)?,
        ))
    }

    /// Fit a new colony out in the woodenware tiers `kit` (box, lid, floor),
    /// set it down in apiary `a`'s next yard slot and select it.
    fn hive_new_colony(&mut self, a: usize, mut hive: Hive, kit: (usize, usize, usize)) {
        let (bt, lt, ft) = kit;
        let pos = self.apiaries[a].pos;
        hive.water_source = self.world.nearest_water(pos);
        hive.set_box_material(0, Material::from_tier(bt));
        hive.lid = Material::from_tier(lt);
        hive.floor = Material::from_tier(ft);
        self.apiaries[a].hives.push(hive);
        self.sel_hive = self.apiaries[a].hives.len() - 1;
    }

    /// The lowest material tier with at least one piece in stock, or `None` when
    /// the store is empty. Splits spend the cheapest woodenware first.
    fn lowest_tier(stock: &[u16; N_TIERS]) -> Option<usize> {
        (0..N_TIERS).find(|&t| stock[t] > 0)
    }

    fn on_key_hive(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc | KeyCode::Enter => {
                if self.frame_swap.take().is_some() {
                    self.current_hive_mut()
                        .note(MsgLevel::Info, "Frame move cancelled");
                } else {
                    self.view = ViewMode::Apiary;
                }
            }
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('[') => {
                self.current_hive_mut().select_frame_dir(-1, 0)
            }
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(']') => {
                self.current_hive_mut().select_frame_dir(1, 0)
            }
            KeyCode::Up | KeyCode::Char('k') => self.current_hive_mut().select_frame_dir(0, 1),
            KeyCode::Down | KeyCode::Char('j') => self.current_hive_mut().select_frame_dir(0, -1),
            KeyCode::Char('m') => self.toggle_frame_swap(),
            KeyCode::Char('b') => self.build_box(true),
            KeyCode::Char('H') => self.build_box(false),
            KeyCode::Char('B') => self.remove_top_box(),
            KeyCode::Char('t') => self.cycle_build_tier(),
            KeyCode::Char('u') => self.upgrade_woodenware(),
            KeyCode::Char('c') => self.sell_comb(),
            KeyCode::Char('X') => self.extract_honey(),
            KeyCode::Char('e') => self.current_hive_mut().toggle_excluder(),
            KeyCode::Char('s') => self.settings_mode = true,
            _ => {}
        }
    }

    /// The apiary the player is currently viewing.
    pub fn current_apiary(&self) -> &Apiary {
        &self.apiaries[self.sel_apiary]
    }

    /// Mutable counterpart to [`current_apiary`].
    pub fn current_apiary_mut(&mut self) -> &mut Apiary {
        &mut self.apiaries[self.sel_apiary]
    }

    /// The material the next built box will use.
    pub fn build_material(&self) -> Material {
        Material::from_tier(self.build_tier)
    }

    /// Cycle the material the next box will be built from (Pine → Cedar → Poly).
    pub fn cycle_build_tier(&mut self) {
        self.build_tier = (self.build_tier + 1) % N_TIERS;
        let m = Material::from_tier(self.build_tier);
        self.set_toast(format!("Build material: {}", m.name()));
    }

    /// Add a box to the selected hive, spending a spare box from the apiary's
    /// stores. `deep` chooses a full-depth box (from `boxes`) versus a shallow
    /// half box (from `half_boxes`). To keep building smooth, this prefers the
    /// player's chosen build tier but falls back to the best box they actually
    /// own — so buying a poly box and pressing build "just works" without first
    /// cycling the material. Refuses (without consuming) if the apiary has no
    /// matching box or the hive is already at full height.
    pub fn build_box(&mut self, deep: bool) {
        let a = self.sel_apiary;
        let tier = {
            let stock = if deep {
                &self.apiaries[a].stores.boxes
            } else {
                &self.apiaries[a].stores.half_boxes
            };
            if stock[self.build_tier] > 0 {
                Some(self.build_tier)
            } else {
                (0..N_TIERS).rev().find(|&t| stock[t] > 0)
            }
        };
        let Some(tier) = tier else {
            let what = if deep { "full boxes" } else { "half boxes" };
            self.set_toast(format!("No {what} in store \u{2014} press $ to buy"));
            return;
        };
        let mat = Material::from_tier(tier);
        if self.current_hive_mut().add_box_of(deep, mat) {
            if deep {
                self.apiaries[a].stores.boxes[tier] -= 1;
            } else {
                self.apiaries[a].stores.half_boxes[tier] -= 1;
            }
            self.build_tier = tier;
        }
    }

    /// Remove the selected hive's top box; if it comes off cleanly the reclaimed
    /// woodenware returns to the apiary's stores at its own tier and depth.
    pub fn remove_top_box(&mut self) {
        let a = self.sel_apiary;
        let bi = self.current_hive().boxes().saturating_sub(1);
        let mat = self.current_hive().box_material(bi);
        let deep = self.current_hive().box_kind(bi) == BoxKind::Deep;
        if self.current_hive_mut().remove_box() {
            let store = if deep {
                &mut self.apiaries[a].stores.boxes
            } else {
                &mut self.apiaries[a].stores.half_boxes
            };
            store[mat.tier()] = store[mat.tier()].saturating_add(1);
        }
    }

    /// Swap in the best-insulating lid and floor the apiary has in stock, if
    /// they beat what the selected hive currently wears. The displaced pieces go
    /// back into stores so nothing is wasted.
    pub fn upgrade_woodenware(&mut self) {
        let a = self.sel_apiary;
        let mut upgraded = false;

        let cur = self.current_hive().floor.tier();
        if let Some(t) = Self::best_above(&self.apiaries[a].stores.floors, cur) {
            self.apiaries[a].stores.floors[t] -= 1;
            self.apiaries[a].stores.floors[cur] =
                self.apiaries[a].stores.floors[cur].saturating_add(1);
            self.current_hive_mut().floor = Material::from_tier(t);
            upgraded = true;
        }

        let cur = self.current_hive().lid.tier();
        if let Some(t) = Self::best_above(&self.apiaries[a].stores.lids, cur) {
            self.apiaries[a].stores.lids[t] -= 1;
            self.apiaries[a].stores.lids[cur] = self.apiaries[a].stores.lids[cur].saturating_add(1);
            self.current_hive_mut().lid = Material::from_tier(t);
            upgraded = true;
        }

        // Upgrade the boxes themselves without disturbing their frames: a box's
        // woodenware is independent of the comb inside it, so even the starting
        // brood box — full of frames and bees — can be swapped for a warmer poly
        // one. Work from the bottom (brood) box up so the most thermally
        // important box gets first pick of limited stock. The displaced box goes
        // back to stores at its own depth and tier.
        let boxes = self.current_hive().boxes();
        for bi in 0..boxes {
            let cur = self.current_hive().box_material(bi).tier();
            let deep = self.current_hive().box_kind(bi) == BoxKind::Deep;
            let best = {
                let store = if deep {
                    &self.apiaries[a].stores.boxes
                } else {
                    &self.apiaries[a].stores.half_boxes
                };
                Self::best_above(store, cur)
            };
            if let Some(t) = best {
                let store = if deep {
                    &mut self.apiaries[a].stores.boxes
                } else {
                    &mut self.apiaries[a].stores.half_boxes
                };
                store[t] -= 1;
                store[cur] = store[cur].saturating_add(1);
                self.current_hive_mut()
                    .set_box_material(bi, Material::from_tier(t));
                upgraded = true;
            }
        }

        if upgraded {
            self.set_toast("Fitted better woodenware from stores");
        } else {
            self.set_toast("No better woodenware in store");
        }
    }

    /// The highest tier above `cur` with at least one piece in stock, or `None`.
    fn best_above(stock: &[u16; N_TIERS], cur: usize) -> Option<usize> {
        (cur + 1..N_TIERS).rev().find(|&t| stock[t] > 0)
    }

    /// Handle input while the supplies-shop overlay is open.
    fn on_key_shop(&mut self, key: KeyEvent) {
        let rows = self.shop_rows().len().max(1);
        self.shop_sel = self.shop_sel.min(rows - 1);
        match key.code {
            KeyCode::Char('$') | KeyCode::Esc | KeyCode::Char('q') => self.shop_mode = false,
            KeyCode::Up | KeyCode::Char('k') => self.shop_sel = (self.shop_sel + rows - 1) % rows,
            KeyCode::Down | KeyCode::Char('j') => self.shop_sel = (self.shop_sel + 1) % rows,
            KeyCode::Enter | KeyCode::Char('+') | KeyCode::Char('b') => self.shop_activate(),
            _ => {}
        }
    }

    /// Rows shown in the market/supplies overlay, in display order. The
    /// extractor row disappears once one is owned. Both the renderer and the
    /// input handler build the list from here so their indices always agree.
    pub fn shop_rows(&self) -> Vec<ShopRow> {
        let mut rows = vec![ShopRow::SellBulk, ShopRow::PackJars];
        if !self.current_apiary().stores.extractor {
            rows.push(ShopRow::BuyExtractor);
        }
        rows.push(ShopRow::BuyJars);
        rows.push(ShopRow::Nuc);
        // The kit comes first among the woodenware: it's what a split needs, and
        // buying it saves three separate trips through the list.
        for t in 0..N_TIERS {
            rows.push(ShopRow::Kit(t));
        }
        for t in 0..N_TIERS {
            rows.push(ShopRow::Box(t));
        }
        for t in 0..N_TIERS {
            rows.push(ShopRow::HalfBox(t));
        }
        for t in 0..N_TIERS {
            rows.push(ShopRow::Lid(t));
        }
        for t in 0..N_TIERS {
            rows.push(ShopRow::Floor(t));
        }
        for v in Vehicle::ALL {
            rows.push(ShopRow::Vehicle(v));
        }
        rows
    }

    /// Perform the highlighted shop row's action (sell, pack, or buy).
    fn shop_activate(&mut self) {
        let rows = self.shop_rows();
        let Some(&row) = rows.get(self.shop_sel) else {
            return;
        };
        self.shop_do(row);
    }

    /// Carry out a single shop row's action (sell, pack, or buy) into the
    /// selected apiary, drawing on the wallet. Public so the GUI's market window
    /// can drive the same buy/sell logic as the TUI overlay.
    pub fn shop_do(&mut self, row: ShopRow) {
        match row {
            ShopRow::SellBulk => self.sell_bulk_honey(),
            ShopRow::PackJars => self.pack_jars(),
            ShopRow::BuyExtractor => self.buy_extractor(),
            ShopRow::BuyJars => self.buy_jars(),
            ShopRow::Nuc => self.buy_nuc(),
            ShopRow::Kit(t) => self.buy_kit(t),
            ShopRow::Box(t) => self.buy_component(0, t),
            ShopRow::HalfBox(t) => self.buy_component(1, t),
            ShopRow::Lid(t) => self.buy_component(2, t),
            ShopRow::Floor(t) => self.buy_component(3, t),
            ShopRow::Vehicle(v) => self.buy_vehicle(v),
        }
    }

    /// Buy `n` of a row in one go, stopping early if the wallet runs dry, and
    /// report the lot as a single message rather than a stream of them.
    ///
    /// Kitting out a new apiary means buying eight boxes and eight frames'
    /// worth of woodenware; clicking a row eight times (and reading eight
    /// toasts) is the sort of thing a menu should be doing for the player.
    pub fn shop_do_n(&mut self, row: ShopRow, n: usize) {
        if !row.stackable() || n <= 1 {
            self.shop_do(row);
            return;
        }
        let start = self.wallet;
        let mut bought = 0usize;
        for _ in 0..n {
            let before = self.wallet;
            self.shop_do(row);
            // A purchase that didn't move the wallet didn't happen: the last
            // one's "not enough money" toast is left standing as the reason.
            if self.wallet == before {
                break;
            }
            bought += 1;
        }
        if bought > 1 {
            self.set_toast(format!(
                "Bought {bought} \u{00d7} {} for ${}",
                row.name(),
                start - self.wallet
            ));
        }
    }

    /// Buy a complete hive kit — one full-depth box, a lid and a floor — of the
    /// given tier in a single purchase. It is exactly what [`perform_split`] (or
    /// a new hive) consumes, so the player doesn't have to pick the three pieces
    /// out of the list one at a time, and it comes at a small bundle discount.
    ///
    /// [`perform_split`]: Self::perform_split
    fn buy_kit(&mut self, tier: usize) {
        let cost = KIT_COST[tier];
        if self.wallet < cost {
            self.set_toast(format!("Not enough money (need ${cost})"));
            return;
        }
        self.wallet -= cost;
        let stores = &mut self.apiaries[self.sel_apiary].stores;
        stores.boxes[tier] = stores.boxes[tier].saturating_add(1);
        stores.lids[tier] = stores.lids[tier].saturating_add(1);
        stores.floors[tier] = stores.floors[tier].saturating_add(1);
        // As with a plain box, preselect the tier so building it is one keypress.
        self.build_tier = tier;
        let mat = Material::from_tier(tier);
        self.set_toast(format!(
            "Bought a {} hive kit \u{2014} box, lid and floor \u{2014} for ${cost}",
            mat.name()
        ));
    }

    /// Buy one woodenware component (0=box, 1=half box, 2=lid, 3=floor) of the
    /// given tier into the selected apiary's stores, drawing from the wallet.
    fn buy_component(&mut self, comp: usize, tier: usize) {
        let (cost, label) = match comp {
            0 => (BOX_COST[tier], "box"),
            1 => (HALF_BOX_COST[tier], "half box"),
            2 => (LID_COST[tier], "lid"),
            _ => (FLOOR_COST[tier], "floor"),
        };
        if self.wallet < cost {
            self.set_toast(format!("Not enough money (need ${cost})"));
            return;
        }
        self.wallet -= cost;
        let stores = &mut self.apiaries[self.sel_apiary].stores;
        match comp {
            0 => stores.boxes[tier] = stores.boxes[tier].saturating_add(1),
            1 => stores.half_boxes[tier] = stores.half_boxes[tier].saturating_add(1),
            2 => stores.lids[tier] = stores.lids[tier].saturating_add(1),
            _ => stores.floors[tier] = stores.floors[tier].saturating_add(1),
        }
        // Buying a (half-)box preselects that tier, so building it in the hive
        // view is a single keypress with no material-cycling first.
        if comp == 0 || comp == 1 {
            self.build_tier = tier;
        }
        let mat = Material::from_tier(tier);
        self.set_toast(format!("Bought a {} {label} for ${cost}", mat.name()));
    }

    /// Buy a honey extractor into the selected apiary (one per apiary).
    fn buy_extractor(&mut self) {
        if self.current_apiary().stores.extractor {
            self.set_toast("This apiary already has an extractor");
            return;
        }
        if self.wallet < EXTRACTOR_COST {
            self.set_toast(format!("Not enough money (need ${EXTRACTOR_COST})"));
            return;
        }
        self.wallet -= EXTRACTOR_COST;
        self.current_apiary_mut().stores.extractor = true;
        self.set_toast(format!("Bought a honey extractor for ${EXTRACTOR_COST}"));
    }

    /// Buy a pack of empty jars into the selected apiary's stores.
    pub fn buy_jars(&mut self) {
        if self.wallet < JAR_PACK_COST {
            self.set_toast(format!("Not enough money (need ${JAR_PACK_COST})"));
            return;
        }
        self.wallet -= JAR_PACK_COST;
        let s = &mut self.current_apiary_mut().stores;
        s.jars = s.jars.saturating_add(JAR_PACK);
        self.set_toast(format!("Bought {JAR_PACK} jars for ${JAR_PACK_COST}"));
    }

    /// Sell all of the selected apiary's bulk (extracted) honey at once, at the
    /// current bulk price.
    pub fn sell_bulk_honey(&mut self) {
        let honey = self.current_apiary().stores.honey;
        if honey == 0 {
            self.set_toast("No extracted honey to sell \u{2014} extract a frame first (X)");
            return;
        }
        let earned = self.bulk_value(&self.current_apiary().stores);
        let s = &mut self.current_apiary_mut().stores;
        s.honey = 0;
        s.honey_kinds.clear();
        self.wallet += earned;
        self.set_toast(format!(
            "Sold {} of bulk honey for ${earned}",
            crate::units::honey_mass(honey as f32)
        ));
    }

    /// What `stores`' bulk honey would fetch at today's price, each variety at
    /// its own multiplier.
    pub fn bulk_value(&self, stores: &Stores) -> u64 {
        Honey::ALL
            .iter()
            .map(|&k| stores.honey_of(k) as f32 * self.market.bulk * k.price_mul())
            .sum::<f32>()
            .round() as u64
    }

    /// Pack as many jars as the apiary's bulk honey and empty jars allow.
    pub fn pack_jars(&mut self) {
        self.pack_jars_up_to(u32::MAX);
    }

    fn pack_jars_up_to(&mut self, limit: u32) -> u32 {
        let possible = Self::packable(&self.current_apiary().stores).min(limit);
        if possible == 0 {
            self.set_toast(format!(
                "Need {} of honey + an empty jar per jar packed",
                crate::units::honey_mass(HONEY_PER_JAR as f32)
            ));
            return 0;
        }
        let s = &mut self.current_apiary_mut().stores;
        // The dearest honey goes into the jars first: they are the dearest way
        // to sell it.
        let mut packed = Vec::new();
        let mut remaining = possible;
        for kind in Honey::ALL {
            let n = (s.honey_of(kind) / HONEY_PER_JAR).min(remaining);
            if n == 0 {
                continue;
            }
            s.take_honey(kind, n * HONEY_PER_JAR);
            s.jars -= n;
            remaining -= n;
            s.add_jars(kind, n);
            packed.push(format!("{n} {}", kind.name()));
        }
        self.set_toast(format!("Packed jars: {}", packed.join(", ")));
        possible - remaining
    }

    /// How many jars `s` could pack, each variety filling jars of its own.
    pub fn packable(s: &Stores) -> u32 {
        let mut jars = s.jars;
        let mut n = 0;
        for kind in Honey::ALL {
            let k = (s.honey_of(kind) / HONEY_PER_JAR).min(jars);
            jars -= k;
            n += k;
        }
        n
    }

    /// Sell the selected frame's capped honey as cut comb: immediate premium
    /// cash, but the drawn comb goes with it (the cells drop to bare).
    pub fn sell_comb(&mut self) {
        if self.view != ViewMode::Hive {
            return;
        }
        let fi = self.current_hive().selected_frame;
        let kind = self.current_hive().frame_variety(fi);
        let n = self.current_hive_mut().sell_comb_frame(fi);
        if n == 0 {
            self.set_toast("No capped honey on this frame to sell");
            return;
        }
        let earned = (n as f32 * self.market.comb * kind.price_mul()).round() as u64;
        self.wallet += earned;
        self.set_toast(format!(
            "Sold frame {} as {} comb for ${earned}",
            fi + 1,
            kind.name()
        ));
    }

    /// Extract the selected frame's honey (needs an extractor): the honey pools
    /// into the apiary's bulk store and the drawn comb is kept on the frame.
    pub fn extract_honey(&mut self) {
        if self.view != ViewMode::Hive {
            return;
        }
        if !self.current_apiary().stores.extractor {
            self.set_toast("No extractor \u{2014} buy one at the $ shop (or sell as comb, c)");
            return;
        }
        let fi = self.current_hive().selected_frame;
        let kind = self.current_hive().frame_variety(fi);
        let n = self.current_hive_mut().extract_frame(fi);
        if n == 0 {
            self.set_toast("No capped honey on this frame to extract");
            return;
        }
        self.current_apiary_mut().stores.add_honey(kind, n);
        self.set_toast(format!(
            "Extracted {} of {} honey from frame {} into bulk",
            crate::units::honey_mass(n as f32),
            kind.name(),
            fi + 1
        ));
    }

    /// Effective blend retail price, including GUI business pricing and reputation.
    pub fn jar_sale_price(&self) -> f32 {
        if self.business_systems_enabled {
            self.market.jar
                * business::RETAIL_PRICE_FACTOR
                * (1.0 + self.business.reputation.min(100) as f32 * 0.002)
        } else {
            self.market.jar
        }
    }

    /// Sell packed jars at the day's jar price, up to what the operation's
    /// retail round will take ([`App::retail_demand`]), trickling the premium
    /// jar income into the wallet.
    fn sell_packed_jars(&mut self) {
        let price = self.jar_sale_price();
        // One round of customers for the whole business, drawn on wherever the
        // jars happen to be packed.
        let mut demand = (RETAIL_BASE + self.retail).floor() as u32;
        let mut sold = 0u32;
        let mut earned = 0u64;
        // Customers take the dearest jars on the shelf first: a variety is
        // what a local round is built on.
        for kind in Honey::ALL {
            for ap in &mut self.apiaries {
                if demand == 0 {
                    break;
                }
                let n = ap.stores.take_jars(kind, demand);
                demand -= n;
                sold += n;
                if self.business_systems_enabled && n > 0 && kind != Honey::Blend {
                    self.business.varietal_sold = true;
                }
                earned += (n as f32 * price * kind.price_mul()).round() as u64;
            }
        }
        // Supplying customers builds the round; the diminishing-returns term
        // keeps a local trade local, so volume beyond it still has to go bulk.
        self.retail += sold as f32 * RETAIL_GAIN * (1.0 - self.retail / RETAIL_CAP).max(0.0);
        self.retail = (self.retail * RETAIL_DECAY).clamp(0.0, RETAIL_CAP);
        if sold > 0 {
            if self.business_systems_enabled {
                self.business.jars_sold += sold as u64;
            }
            self.wallet += earned;
            self.set_toast(format!("Sold {sold} jar(s) of honey for ${earned}"));
        }
    }

    /// Swap two frames over — within one hive, or between two hives standing in
    /// the same apiary. Moving a frame of brood into a weak colony, or spreading
    /// a heavy honey frame around the yard, is everyday beekeeping, so the frame
    /// bench lets the player drag one straight from stack to stack.
    ///
    /// A frame only ever changes places with a slot of the same depth, and the
    /// queen's own frame never leaves her hive: carrying her into another colony
    /// by a slip of the mouse would kill one of the two queens, so she has to be
    /// moved deliberately with a split instead.
    ///
    /// Dropping a frame back on itself is a no-op and reports an empty message.
    pub fn move_frame(&mut self, src: FrameRef, dst: FrameRef) -> Result<String, String> {
        if src == dst {
            return Ok(String::new());
        }
        let sel_apiary = self.sel_apiary;
        let ap = self
            .apiaries
            .get_mut(sel_apiary)
            .ok_or("No apiary selected")?;
        let ok_slot = |h: &Hive, fi: usize| fi < h.frames.len();
        let hive_a = ap.hives.get(src.hive).ok_or("No such hive")?;
        let hive_b = ap.hives.get(dst.hive).ok_or("No such hive")?;
        if !ok_slot(hive_a, src.frame) || !ok_slot(hive_b, dst.frame) {
            return Err("No such frame".to_string());
        }

        // Within one hive the hive itself owns the rules (depth, the queen
        // riding along with her comb, the redraw); reuse them rather than
        // keeping a second copy here.
        if src.hive == dst.hive {
            let hive = &mut ap.hives[src.hive];
            return if hive.swap_frames(src.frame, dst.frame) {
                Ok(format!(
                    "Swapped frames {} and {}",
                    src.frame + 1,
                    dst.frame + 1
                ))
            } else {
                Err("Frames of different depth can't swap slots".to_string())
            };
        }

        if hive_a.frames[src.frame].rows != hive_b.frames[dst.frame].rows {
            return Err("Frames of different depth can't swap slots".to_string());
        }
        if hive_a.queen_frame == src.frame || hive_b.queen_frame == dst.frame {
            return Err("The queen is on that frame — split the hive to move her".to_string());
        }

        // Two hives out of the same Vec: split the slice so both are borrowed at
        // once, keeping the source in `a` and the destination in `b` whichever
        // way round the indices run.
        let (a, b) = if src.hive < dst.hive {
            let (left, right) = ap.hives.split_at_mut(dst.hive);
            (&mut left[src.hive], &mut right[0])
        } else {
            let (left, right) = ap.hives.split_at_mut(src.hive);
            (&mut right[0], &mut left[dst.hive])
        };
        std::mem::swap(&mut a.frames[src.frame], &mut b.frames[dst.frame]);
        for (hive, slot, other) in [
            (&mut *a, src.frame, dst.hive),
            (&mut *b, dst.frame, src.hive),
        ] {
            hive.selected_frame = slot;
            hive.recount();
            hive.reset_interior_anim();
            hive.note(
                MsgLevel::Notice,
                format!("Frame {} swapped with hive {}", slot + 1, other + 1),
            );
        }
        Ok(format!(
            "Swapped hive {}'s frame {} with hive {}'s frame {}",
            src.hive + 1,
            src.frame + 1,
            dst.hive + 1,
            dst.frame + 1
        ))
    }

    /// Lift a whole box off one hive and set it down on another (or at another
    /// height on the same hive).
    ///
    /// This is the eight-frames-at-once gesture: taking the crop off, nadiring
    /// a drawn super under the honey, or handing a box of stores to a colony
    /// that is light. The brood box never moves — it sits on the floor over the
    /// entrance — and the queen never rides to another colony in a box, since
    /// that is a split, not a shuffle.
    pub fn move_box(&mut self, src: BoxRef, dst: BoxRef) -> Result<String, String> {
        let sel_apiary = self.sel_apiary;
        let ap = self
            .apiaries
            .get_mut(sel_apiary)
            .ok_or("No apiary selected")?;
        let boxes_a = ap.hives.get(src.hive).ok_or("No such hive")?.boxes();
        let boxes_b = ap.hives.get(dst.hive).ok_or("No such hive")?.boxes();
        if src.box_i == 0 {
            return Err("The brood box stays on the floor".to_string());
        }
        if src.box_i >= boxes_a {
            return Err("No such box".to_string());
        }
        if dst.box_i == 0 {
            return Err("Nothing goes under the brood box".to_string());
        }
        if src.hive == dst.hive && (dst.box_i == src.box_i || dst.box_i == src.box_i + 1) {
            // Dropping a box back where it came from.
            return Ok(String::new());
        }

        if src.hive == dst.hive {
            let hive = &mut ap.hives[src.hive];
            let lifted = hive.lift_box(src.box_i).ok_or("That box can't be lifted")?;
            // Boxes above the lifted one have dropped a place, so a target
            // higher up the stack has moved down with them.
            let at = if dst.box_i > src.box_i {
                dst.box_i - 1
            } else {
                dst.box_i
            };
            hive.set_box_down(at, lifted);
            let msg = format!("Restacked box {} as box {}", src.box_i + 1, at + 1);
            hive.note(MsgLevel::Notice, msg.clone());
            return Ok(msg);
        }

        if boxes_b >= crate::sim::interior::MAX_BOXES {
            return Err("That hive is already at its full height".to_string());
        }
        {
            let hive_a = &ap.hives[src.hive];
            let fpb = crate::sim::interior::FRAMES_PER_BOX;
            let start = src.box_i * fpb;
            if (start..start + fpb).contains(&hive_a.queen_frame) {
                return Err("The queen is in that box — split the hive to move her".to_string());
            }
        }

        let (a, b) = if src.hive < dst.hive {
            let (left, right) = ap.hives.split_at_mut(dst.hive);
            (&mut left[src.hive], &mut right[0])
        } else {
            let (left, right) = ap.hives.split_at_mut(src.hive);
            (&mut right[0], &mut left[dst.hive])
        };
        let lifted = a.lift_box(src.box_i).ok_or("That box can't be lifted")?;
        let frames = lifted.frames.len();
        let at = dst.box_i.min(b.boxes());
        if !b.set_box_down(at, lifted) {
            return Err("That hive is already at its full height".to_string());
        }
        a.note(
            MsgLevel::Notice,
            format!("Box {} went over to hive {}", src.box_i + 1, dst.hive + 1),
        );
        b.note(
            MsgLevel::Notice,
            format!("Took a box of {frames} frames from hive {}", src.hive + 1),
        );
        Ok(format!(
            "Moved hive {}'s box {} onto hive {}",
            src.hive + 1,
            src.box_i + 1,
            dst.hive + 1
        ))
    }

    /// Pick up the selected frame for relocation, or — if a frame is already
    /// held — drop it onto the current selection, swapping the two frames'
    /// contents. Picking up and dropping the same frame just cancels.
    pub fn toggle_frame_swap(&mut self) {
        let sel = self.current_hive_mut().selected_frame;
        match self.frame_swap.take() {
            None => {
                self.frame_swap = Some(sel);
                self.current_hive_mut().note(
                    MsgLevel::Info,
                    "Frame picked up \u{2014} move to a slot and press m",
                );
            }
            Some(src) if src == sel => {
                self.current_hive_mut()
                    .note(MsgLevel::Info, "Frame move cancelled");
            }
            Some(src) => {
                if self.current_hive_mut().swap_frames(src, sel) {
                    self.current_hive_mut().note(
                        MsgLevel::Notice,
                        format!("Swapped frame {} with {}", src + 1, sel + 1),
                    );
                } else {
                    // The swap was refused (e.g. different depth); keep the
                    // frame held so the player can pick a valid slot. The hive
                    // has already set an explanatory warning.
                    self.frame_swap = Some(src);
                }
            }
        }
    }

    fn on_key_settings(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('s') | KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => {
                self.settings_mode = false;
            }
            KeyCode::Up | KeyCode::Char('k') => self.select_setting(-1),
            KeyCode::Down | KeyCode::Char('j') => self.select_setting(1),
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('-') | KeyCode::Char('_') => {
                self.adjust_setting(-1)
            }
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('+') | KeyCode::Char('=') => {
                self.adjust_setting(1)
            }
            _ => {}
        }
    }

    fn select_setting(&mut self, dir: i32) {
        let n = SettingField::ALL.len() as i32;
        self.selected_setting = ((self.selected_setting as i32 + dir).rem_euclid(n)) as usize;
    }

    fn adjust_setting(&mut self, dir: i32) {
        let field = SettingField::ALL[self.selected_setting];
        let d = dir as f32;
        let season = self.edit_season;
        match field {
            SettingField::Season => self.cycle_edit_season(dir),
            SettingField::Gatherer | SettingField::Water | SettingField::Scout => {
                self.set_role_frac(field, d * 0.05)
            }
            SettingField::PollenRatio => step(
                &mut self
                    .current_hive_mut()
                    .settings
                    .get_mut(season)
                    .pollen_ratio,
                d * 0.05,
                0.0,
                1.0,
            ),
            SettingField::EggRate => step(
                &mut self.current_hive_mut().settings.get_mut(season).egg_rate,
                d * 0.05,
                0.0,
                1.0,
            ),
            SettingField::TargetEmpty => step(
                &mut self
                    .current_hive_mut()
                    .settings
                    .get_mut(season)
                    .target_empty,
                d * 0.05,
                0.0,
                1.0,
            ),
            SettingField::ScoutRange => step(
                &mut self.current_hive_mut().settings.get_mut(season).scout_range,
                d,
                SCOUT_RANGE_MIN,
                SCOUT_RANGE_MAX,
            ),
        }
    }

    /// Move the edited season forward/back through Spring→Summer→Autumn→Winter.
    fn cycle_edit_season(&mut self, dir: i32) {
        const ORDER: [Season; 4] = [
            Season::Spring,
            Season::Summer,
            Season::Autumn,
            Season::Winter,
        ];
        let i = ORDER
            .iter()
            .position(|&s| s == self.edit_season)
            .unwrap_or(0) as i32;
        let n = ORDER.len() as i32;
        self.edit_season = ORDER[((i + dir).rem_euclid(n)) as usize];
    }

    /// Adjust one role fraction. The four forager roles may sum to at most 1;
    /// whatever is left over becomes house bees, so nudging one role down grows
    /// the in-hive worker pool rather than reshuffling the other roles.
    fn set_role_frac(&mut self, field: SettingField, delta: f32) {
        let season = self.edit_season;
        let s = self.current_hive_mut().settings.get_mut(season);
        let (cur, others) = match field {
            SettingField::Gatherer => (s.gatherer_frac, s.water_frac + s.scout_frac),
            SettingField::Water => (s.water_frac, s.gatherer_frac + s.scout_frac),
            SettingField::Scout => (s.scout_frac, s.gatherer_frac + s.water_frac),
            _ => return,
        };
        let ceiling = (1.0 - others).max(0.0);
        let new_val = (cur + delta).clamp(0.0, ceiling);
        match field {
            SettingField::Gatherer => s.gatherer_frac = new_val,
            SettingField::Water => s.water_frac = new_val,
            SettingField::Scout => s.scout_frac = new_val,
            _ => {}
        }
    }

    /// Set an outdoor role's share (Gatherer/Water/Scout) to an absolute value
    /// for the season currently being edited, routed through [`set_role_frac`]'s
    /// ceiling so the three never exceed the whole force (the rest are house
    /// bees). Lets the GUI drive the roles with plain sliders while keeping the
    /// TUI's balancing rule as the single source of truth.
    pub fn set_role_frac_to(&mut self, field: SettingField, value: f32) {
        let season = self.edit_season;
        let cur = {
            let s = self.current_hive().settings.get(season);
            match field {
                SettingField::Gatherer => s.gatherer_frac,
                SettingField::Water => s.water_frac,
                SettingField::Scout => s.scout_frac,
                _ => return,
            }
        };
        self.set_role_frac(field, value - cur);
    }

    /// The inclusive range (in tiles) a hive's scout range may be tuned to, so
    /// the GUI can build a slider over the same bounds the TUI clamps to.
    pub fn scout_range_bounds(&self) -> (f32, f32) {
        (SCOUT_RANGE_MIN, SCOUT_RANGE_MAX)
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press && key.kind != KeyEventKind::Repeat {
            return;
        }
        // A pending quit confirmation is modal: it swallows every key until the
        // player decides, so nothing is lost by a stray press.
        if self.quit_prompt {
            match key.code {
                KeyCode::Char('s') | KeyCode::Char('S') => {
                    self.save_game();
                    self.running = false;
                }
                KeyCode::Char('d')
                | KeyCode::Char('D')
                | KeyCode::Char('n')
                | KeyCode::Char('N') => {
                    self.running = false;
                }
                KeyCode::Char('c') | KeyCode::Char('C') | KeyCode::Esc | KeyCode::Char('q') => {
                    self.quit_prompt = false;
                }
                _ => {}
            }
            return;
        }
        // The About overlay is modal: the next key simply dismisses it. It
        // is tested before the help because the help is what raises it.
        if self.show_about {
            self.show_about = false;
            return;
        }
        // The help overlay is modal, and the next key dismisses it — except
        // `A`, which trades it for the About overlay. That is the terminal's
        // one route to the data credits, and it mirrors the GUI's "About &
        // data sources" button sitting at the foot of the same help window.
        if self.show_help {
            self.show_help = false;
            if matches!(key.code, KeyCode::Char('a') | KeyCode::Char('A')) {
                self.show_about = true;
            }
            return;
        }
        // The colony event-log overlay is modal too: any key closes it.
        if self.show_log {
            self.show_log = false;
            return;
        }
        // The supplies shop is modal: it captures input until closed so the
        // player can browse and buy woodenware without disturbing the view.
        if self.shop_mode {
            self.on_key_shop(key);
            return;
        }
        // The split overlay is modal: it captures input while the player picks
        // frames and confirms (or cancels) splitting the selected hive.
        if self.split_mode {
            self.on_key_split(key);
            self.surface_hive_banner();
            return;
        }
        // Global controls available in every view.
        match key.code {
            KeyCode::Char('?') => {
                self.show_help = true;
                return;
            }
            KeyCode::Char('L') => {
                self.show_log = true;
                return;
            }
            // The operation dashboard is reachable from anywhere: it is the
            // screen the player lives on once there are more colonies than
            // they can hold in their head.
            KeyCode::Char('o') => {
                self.view = ViewMode::Operation;
                let n = self.colonies().len();
                self.op_sel = self.op_sel.min(n.saturating_sub(1));
                return;
            }
            KeyCode::Char('$') => {
                self.shop_mode = true;
                self.shop_sel = 0;
                return;
            }
            KeyCode::Char(' ') => {
                self.toggle_pause();
                return;
            }
            KeyCode::Char('1') => {
                self.speed = Speed::X1;
                return;
            }
            KeyCode::Char('2') => {
                self.speed = Speed::X2;
                return;
            }
            KeyCode::Char('3') => {
                self.speed = Speed::X4;
                return;
            }
            KeyCode::Char('4') => {
                self.speed = Speed::X8;
                return;
            }
            KeyCode::Char('5') => {
                self.speed = Speed::X16;
                return;
            }
            KeyCode::Char('6') => {
                self.speed = Speed::X32;
                return;
            }
            KeyCode::F(5) => {
                self.save_game();
                return;
            }
            KeyCode::F(9) => {
                self.load_game();
                return;
            }
            _ => {}
        }
        // While editing settings, keys drive the slider list (in any view).
        if self.settings_mode {
            self.on_key_settings(key);
            return;
        }
        match self.view {
            ViewMode::Overworld => self.on_key_overworld(key),
            ViewMode::Apiary => self.on_key_apiary(key),
            ViewMode::Hive => self.on_key_hive(key),
            ViewMode::Operation => self.on_key_operation(key),
            ViewMode::Resource => {
                if matches!(key.code, KeyCode::Char('q') | KeyCode::Esc | KeyCode::Enter) {
                    self.view = ViewMode::Overworld;
                }
            }
        }
        // A key press may have raised a colony message (adding a box, moving a
        // frame); surface it even while paused, when tick() isn't running.
        self.surface_hive_banner();
    }
}
