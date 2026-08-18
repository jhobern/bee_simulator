use std::time::{Duration, Instant};

use rand::rngs::StdRng;
use rand::SeedableRng;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use serde::{Deserialize, Serialize};

use crate::sim::hex;
use crate::sim::time::DAYS_PER_YEAR;
use crate::sim::{
    Apiary, BoxKind, Clock, Hive, HiveSettings, MapKind, Market, Material, Month, MsgLevel, Season,
    Terrain, Weather, World, APIARY_COST, BOX_COST, EXTRACTOR_COST, FLOOR_COST, HALF_BOX_COST,
    HONEY_PER_JAR, JAR_PACK, JAR_PACK_COST, JAR_SALES_PER_DAY, KIT_COST, LID_COST, MIN_APIARY_DIST,
    N_TIERS, QUEEN_COST, TICKS_PER_DAY,
};

/// Where a saved game is written to / read from. Binary format (see
/// [`App::encode_save`]), no longer the old human-readable JSON.
pub const SAVE_PATH: &str = "bee_save.dat";

/// Magic bytes + format version prefixing every save file, so a future format
/// change can be detected (and old/foreign files rejected) cleanly.
const SAVE_MAGIC: &[u8; 4] = b"BEEB";
/// Bumped to 11 when the world became hexagonal: saves carry positions and the
/// fog-of-war overlay in grid coordinates whose meaning (and, on the Tasmania
/// map, whose column count) changed, so older files can't be read across.
const SAVE_VERSION: u8 = 12;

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
        }
    }
}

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
    pub const ALL: [SettingField; 8] = [
        SettingField::Season,
        SettingField::PollenRatio,
        SettingField::Gatherer,
        SettingField::Water,
        SettingField::Scout,
        SettingField::EggRate,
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
            SettingField::ScoutRange => {
                ((s.scout_range - SCOUT_RANGE_MIN) / (SCOUT_RANGE_MAX - SCOUT_RANGE_MIN))
                    .clamp(0.0, 1.0)
            }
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
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Speed::Paused => "Paused",
            Speed::X1 => "1x",
            Speed::X2 => "2x",
            Speed::X4 => "4x",
            Speed::X8 => "8x",
            Speed::X16 => "16x",
        }
    }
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
            ShopRow::Kit(t) => format!("{} hive kit", Material::from_tier(t).name()),
            ShopRow::Box(t) => format!("{} box", Material::from_tier(t).name()),
            ShopRow::HalfBox(t) => format!("{} half box", Material::from_tier(t).name()),
            ShopRow::Lid(t) => format!("{} lid", Material::from_tier(t).name()),
            ShopRow::Floor(t) => format!("{} floor", Material::from_tier(t).name()),
        }
    }

    /// What one of this row costs, or `None` for the rows that sell rather than
    /// buy. Lets a caller work out how many the wallet can stand.
    pub fn unit_cost(self) -> Option<u64> {
        match self {
            ShopRow::SellBulk | ShopRow::PackJars => None,
            ShopRow::BuyExtractor => Some(EXTRACTOR_COST),
            ShopRow::BuyJars => Some(JAR_PACK_COST),
            ShopRow::Kit(t) => Some(KIT_COST[t]),
            ShopRow::Box(t) => Some(BOX_COST[t]),
            ShopRow::HalfBox(t) => Some(HALF_BOX_COST[t]),
            ShopRow::Lid(t) => Some(LID_COST[t]),
            ShopRow::Floor(t) => Some(FLOOR_COST[t]),
        }
    }

    /// Whether buying several at once means anything. Selling and packing
    /// already work on everything the apiary has, and an apiary only ever needs
    /// the one extractor.
    pub fn stackable(self) -> bool {
        !matches!(
            self,
            ShopRow::SellBulk | ShopRow::PackJars | ShopRow::BuyExtractor
        )
    }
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
    /// A monotonic clock started at launch, used to animate purely-decorative
    /// motion (the apiary yard's ambient bees) smoothly at render rate rather
    /// than in choppy sim ticks. Runtime-only, never persisted.
    anim_start: Instant,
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

/// The persistable slice of the game — everything needed to restore play,
/// leaving out purely-runtime bits like the RNG and the quit flag.
#[derive(Serialize, Deserialize)]
pub struct SaveGame {
    /// The world seed + map kind the tile grid is regenerated from on load,
    /// rather than storing every tile (terrain and forage are deterministic).
    seed: u32,
    map: MapKind,
    /// The fog-of-war overlay: one bit per tile (row-major), the only per-tile
    /// state the player changes. Nectar/pollen levels are intentionally *not*
    /// saved — they regrow from the regenerated map.
    explored: Vec<u8>,
    apiaries: Vec<Apiary>,
    #[serde(default)]
    sel_apiary: usize,
    #[serde(default)]
    sel_hive: usize,
    #[serde(default = "default_wallet")]
    wallet: u64,
    #[serde(default)]
    market: Market,
    clock: Clock,
    cursor: (i32, i32),
    zoom: u16,
    view: ViewMode,
    speed: Speed,
    settings_mode: bool,
    selected_setting: usize,
    #[serde(default = "default_edit_season")]
    edit_season: Season,
}

fn default_edit_season() -> Season {
    Season::Spring
}

fn default_wallet() -> u64 {
    STARTING_WALLET
}

/// Bit-pack the world's fog-of-war (`explored`) flags, row-major, one bit per
/// tile (LSB-first within each byte). This is the only per-tile state a save
/// carries; gzip then shrinks the long unexplored runs to almost nothing.
fn pack_explored(world: &World) -> Vec<u8> {
    let mut bits = vec![0u8; world.tiles.len().div_ceil(8)];
    for (i, t) in world.tiles.iter().enumerate() {
        if t.explored {
            bits[i >> 3] |= 1 << (i & 7);
        }
    }
    bits
}

/// Re-apply a packed fog overlay onto a freshly regenerated world. Tiles beyond
/// the overlay (e.g. a grid that somehow grew) default to unexplored.
fn apply_explored(world: &mut World, bits: &[u8]) {
    for (i, t) in world.tiles.iter_mut().enumerate() {
        let byte = bits.get(i >> 3).copied().unwrap_or(0);
        t.explored = (byte >> (i & 7)) & 1 == 1;
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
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
        // alternative to the baked coastline).
        let map = if std::env::var("BEE_MAP").as_deref() == Ok("procedural") {
            MapKind::Procedural { w: 287, h: 170 }
        } else {
            MapKind::Tasmania
        };
        Self::with_seed_map(seed, map)
    }

    /// A fresh game on an explicit map, so the new-game menu can offer the
    /// choice the `BEE_MAP` environment variable used to be the only way to
    /// make.
    pub fn with_seed_map(seed: u32, map: MapKind) -> Self {
        let mut rng = StdRng::seed_from_u64(seed as u64);
        let world = match map {
            MapKind::Procedural { w, h } => World::generate(w, h, seed, &mut rng),
            MapKind::Tasmania => World::tasmania(seed, &mut rng),
        };
        let clock = Clock::new();
        let mut hive = Hive::new(world.hive_pos, clock.tick, &mut rng);
        hive.water_source = world.nearest_water(world.hive_pos);
        let cursor = world.hive_pos;
        App {
            world,
            seed,
            map,
            apiaries: vec![Apiary::with_hive(hive)],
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
            frame_swap: None,
            last_autosave_season: clock.season(),
            toast: None,
            banner: None,
            show_log: false,
            anim_start: Instant::now(),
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
        }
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
    pub fn banner(&self) -> Option<(MsgLevel, &str)> {        match &self.banner {
            Some((lvl, m, exp)) if Instant::now() < *exp => Some((*lvl, m.as_str())),
            _ => None,
        }
    }

    /// Capture the current game state into a serialisable snapshot.
    pub fn save_snapshot(&self) -> SaveGame {
        SaveGame {
            seed: self.seed,
            map: self.map,
            explored: pack_explored(&self.world),
            apiaries: self.apiaries.clone(),
            sel_apiary: self.sel_apiary,
            sel_hive: self.sel_hive,
            wallet: self.wallet,
            market: self.market,
            clock: self.clock,
            cursor: self.cursor,
            zoom: self.zoom,
            view: self.view,
            speed: self.speed,
            settings_mode: self.settings_mode,
            selected_setting: self.selected_setting,
            edit_season: self.edit_season,
        }
    }

    /// Overwrite the live game state from a snapshot (keeps the RNG and quit
    /// flag as they are). The world is regenerated from the saved seed + map and
    /// the fog overlay is re-applied; the player's honey stores etc. ride along
    /// in `apiaries`.
    pub fn apply_snapshot(&mut self, save: SaveGame) {
        self.seed = save.seed;
        self.map = save.map;
        self.world = World::from_seed(save.seed, save.map);
        apply_explored(&mut self.world, &save.explored);
        self.apiaries = save.apiaries;
        self.sel_apiary = save.sel_apiary.min(self.apiaries.len().saturating_sub(1));
        let hive_count = self
            .apiaries
            .get(self.sel_apiary)
            .map_or(0, |a| a.hives.len());
        self.sel_hive = save.sel_hive.min(hive_count.saturating_sub(1));
        self.wallet = save.wallet;
        self.market = save.market;
        for ap in &mut self.apiaries {
            for hive in &mut ap.hives {
                hive.normalize_frames();
            }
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
        if self.speed != Speed::Paused {
            self.last_speed = self.speed;
        }
    }

    /// Encode the current game into the compact binary save format: a small
    /// magic/version header followed by gzip-compressed bincode. This is far
    /// smaller than the old JSON (the world grid compresses especially well).
    pub fn encode_save(&self) -> Result<Vec<u8>, String> {
        Self::encode_snapshot(&self.save_snapshot())
    }

    /// Encode an explicit snapshot — shared by [`encode_save`] and tests.
    pub fn encode_snapshot(snap: &SaveGame) -> Result<Vec<u8>, String> {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;

        let raw = bincode::serialize(snap).map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(raw.len() / 2 + 8);
        out.extend_from_slice(SAVE_MAGIC);
        out.push(SAVE_VERSION);
        let mut gz = GzEncoder::new(out, Compression::default());
        gz.write_all(&raw).map_err(|e| e.to_string())?;
        gz.finish().map_err(|e| e.to_string())
    }

    /// Decode bytes produced by [`encode_save`] back into a snapshot, checking
    /// the header first so stray/old files fail with a clear message.
    pub fn decode_save(bytes: &[u8]) -> Result<SaveGame, String> {
        use flate2::read::GzDecoder;
        use std::io::Read;

        if bytes.len() < 5 || &bytes[..4] != SAVE_MAGIC {
            return Err("not a bee save file".to_string());
        }
        if bytes[4] != SAVE_VERSION {
            return Err(format!("unsupported save version {}", bytes[4]));
        }
        let mut gz = GzDecoder::new(&bytes[5..]);
        let mut raw = Vec::new();
        gz.read_to_end(&mut raw).map_err(|e| e.to_string())?;
        bincode::deserialize(&raw).map_err(|e| e.to_string())
    }

    /// Serialise the game to `SAVE_PATH`, using `ok_msg` as the toast text on
    /// success.
    fn write_save(&mut self, ok_msg: String) {
        let result = self
            .encode_save()
            .and_then(|bytes| std::fs::write(SAVE_PATH, bytes).map_err(|e| e.to_string()));
        match result {
            Ok(()) => self.set_toast(ok_msg),
            Err(e) => self.set_toast(format!("Save failed: {e}")),
        }
    }

    /// Serialise the game to `SAVE_PATH` (player-initiated save).
    pub fn save_game(&mut self) {
        self.write_save(format!("Game saved to {SAVE_PATH}"));
    }

    /// Autosave triggered when the season rolls over. It has its own slot, so
    /// the game turning a season can never quietly overwrite the save the
    /// player made on purpose.
    pub fn autosave(&mut self) {
        let path = SaveSlot::Auto.path();
        match self
            .encode_save()
            .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()))
        {
            Ok(()) => self.set_toast("Autosaved \u{2014} new season".to_string()),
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
            .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()))
        {
            Ok(()) => {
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
        let parsed = std::fs::read(slot.path_in(dir))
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
        match std::fs::remove_file(slot.path_in(dir)) {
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
                state: match std::fs::read(slot.path_in(dir)) {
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
        *self = fresh;
        self.running = running;
        self.set_toast(format!("New game \u{2014} seed {seed}"));
    }

    /// Restore the game from `SAVE_PATH`, if it exists and parses.
    pub fn load_game(&mut self) {
        let parsed = std::fs::read(SAVE_PATH)
            .map_err(|e| e.to_string())
            .and_then(|bytes| Self::decode_save(&bytes));
        match parsed {
            Ok(save) => {
                self.apply_snapshot(save);
                self.set_toast(format!("Game loaded from {SAVE_PATH}"));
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

    pub fn tick(&mut self) {
        self.clock.advance();
        // Once per simulated day, nudge market prices and trickle out jar sales.
        if self.clock.tick.is_multiple_of(TICKS_PER_DAY) {
            self.market.drift(&mut self.rng);
            self.sell_packed_jars();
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
        for (ai, ap) in self.apiaries.iter_mut().enumerate() {
            let climate = ap.region().climate();
            ap.weather.update(&self.clock, &climate, &mut self.rng);
            let ff = Self::forage_factor(&self.clock, &ap.weather);
            let temp = ap.weather.temperature(&self.clock);
            let flight = ap.weather.sky.flight_speed_factor();
            let scout = ap.weather.sky.scout_range_factor();
            let rain = ap.weather.sky.rain_kind();
            for (hi, hive) in ap.hives.iter_mut().enumerate() {
                hive.economy_step(&self.clock, temp, &mut self.rng);
                hive.forage_step(
                    &self.clock,
                    &mut self.world,
                    ff,
                    flight,
                    scout,
                    rain,
                    &mut self.rng,
                );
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
    }

    fn move_cursor(&mut self, dx: i32, dy: i32) {
        // When zoomed out, one screen cell covers several hexes, so step the
        // cursor by a whole cell's worth per press — otherwise it moves within
        // the same visible cell and appears not to move at all. Columns are
        // narrower than rows are tall, so the two axes step differently.
        let (step_x, step_y) = crate::ui::overworld::zoom_step(self.zoom);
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
                self.zoom = (self.zoom + 1).min(crate::ui::overworld::ZOOM_MAX)
            }
            KeyCode::Char('-') | KeyCode::Char('_') => self.zoom = self.zoom.saturating_sub(1),
            KeyCode::Enter => {
                if let Some(ai) = self.apiary_at(self.cursor) {
                    // Open the zoomed-in apiary yard.
                    self.sel_apiary = ai;
                    self.sel_hive = self.sel_hive.min(self.apiaries[ai].hives.len().saturating_sub(1));
                    self.view = ViewMode::Apiary;
                } else if self
                    .world
                    .get(self.cursor.0, self.cursor.1)
                    .map(|t| {
                        t.explored
                            && (t.flowers.is_some()
                                || matches!(
                                    t.terrain,
                                    Terrain::Forest | Terrain::Meadow | Terrain::Grass
                                ))
                    })
                    .unwrap_or(false)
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
    /// wallet, that the tile is explored open land (not water), and that it sits
    /// clear of every existing apiary, then deducts the cost, spawns a starter
    /// hive there and selects the new yard.
    pub fn buy_apiary(&mut self) {
        let pos = self.cursor;
        if self.apiary_at(pos).is_some() {
            self.set_toast("An apiary already stands here");
            return;
        }
        let land_ok = self
            .world
            .get(pos.0, pos.1)
            .map(|t| matches!(t.terrain, Terrain::Grass | Terrain::Meadow | Terrain::Forest))
            .unwrap_or(false);
        if !land_ok {
            self.set_toast("Need open land (grass, meadow or forest) to place an apiary");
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
        let mut hive = Hive::new(pos, self.clock.tick, &mut self.rng);
        hive.water_source = self.world.nearest_water(pos);
        self.apiaries.push(Apiary::with_hive(hive));
        // Clear the fog around the new home so its bees have somewhere to forage.
        for (x, y) in hex::disc(pos.0, pos.1, 5) {
            self.world.reveal(x, y);
        }
        self.sel_apiary = self.apiaries.len() - 1;
        self.sel_hive = 0;
        self.set_toast(format!(
            "Apiary placed for ${APIARY_COST} \u{2014} press Enter to open the yard"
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

    /// Whether a new apiary could be bought onto the cursor tile: explored open
    /// land, empty of any apiary, and clear of every existing yard. Ignores the
    /// wallet so the panel can advertise the price even when the player is short.
    pub fn can_place_apiary_here(&self) -> bool {
        let pos = self.cursor;
        if self.apiary_at(pos).is_some() {
            return false;
        }
        let land_ok = self
            .world
            .get(pos.0, pos.1)
            .map(|t| matches!(t.terrain, Terrain::Grass | Terrain::Meadow | Terrain::Forest))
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
                    self.set_toast(format!("A queen costs ${QUEEN_COST} \u{2014} not enough money"));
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
                (1, 0) => self.split_nuc_cursor = (self.split_nuc_cursor + 1).min(self.split_nuc_max()),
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
            Ok(false) => {
                self.set_toast("Split off a queenless nucleus \u{2014} a queen comes in ~half a season")
            }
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
            return Err("Split needs a spare box, lid and floor \u{2014} buy a hive kit at the shop");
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
        let a = self.sel_apiary;
        if self.apiaries[a].next_slot_offset().is_none() {
            return Err("Apiary is full \u{2014} no room to split");
        }
        let stores = &self.apiaries[a].stores;
        let (box_t, lid_t, floor_t) = (
            Self::lowest_tier(&stores.boxes),
            Self::lowest_tier(&stores.lids),
            Self::lowest_tier(&stores.floors),
        );
        let (Some(bt), Some(lt), Some(ft)) = (box_t, lid_t, floor_t) else {
            return Err("Split needs a spare box, lid and floor");
        };
        let buy_queen = buy_queen_requested && self.wallet >= QUEEN_COST;

        self.apiaries[a].stores.boxes[bt] -= 1;
        self.apiaries[a].stores.lids[lt] -= 1;
        self.apiaries[a].stores.floors[ft] -= 1;
        if buy_queen {
            self.wallet -= QUEEN_COST;
        }

        // The split's bees rejoin the apiary on its own tile so the whole yard
        // clusters in one place on the overworld; the yard view still lays the
        // hives out side by side by their slot index, not their map position.
        let pos = self.apiaries[a].pos;
        let now = self.clock.tick;
        let parent = self.sel_hive;
        let mut child = self.apiaries[a].hives[parent].split_into(pos, now, take);
        child.water_source = self.world.nearest_water(pos);
        child.set_box_material(0, Material::from_tier(bt));
        child.lid = Material::from_tier(lt);
        child.floor = Material::from_tier(ft);
        if buy_queen {
            child.requeen();
        }
        self.apiaries[a].hives.push(child);
        self.sel_hive = self.apiaries[a].hives.len() - 1;
        Ok(buy_queen)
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
                    self.current_hive_mut().note(MsgLevel::Info, "Frame move cancelled");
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
            self.apiaries[a].stores.lids[cur] =
                self.apiaries[a].stores.lids[cur].saturating_add(1);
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
                self.current_hive_mut().set_box_material(bi, Material::from_tier(t));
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
            KeyCode::Up | KeyCode::Char('k') => {
                self.shop_sel = (self.shop_sel + rows - 1) % rows
            }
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
            ShopRow::Kit(t) => self.buy_kit(t),
            ShopRow::Box(t) => self.buy_component(0, t),
            ShopRow::HalfBox(t) => self.buy_component(1, t),
            ShopRow::Lid(t) => self.buy_component(2, t),
            ShopRow::Floor(t) => self.buy_component(3, t),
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
    fn buy_jars(&mut self) {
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
    fn sell_bulk_honey(&mut self) {
        let honey = self.current_apiary().stores.honey;
        if honey == 0 {
            self.set_toast("No extracted honey to sell \u{2014} extract a frame first (X)");
            return;
        }
        let earned = (honey as f32 * self.market.bulk).round() as u64;
        self.current_apiary_mut().stores.honey = 0;
        self.wallet += earned;
        self.set_toast(format!("Sold {honey} bulk honey for ${earned}"));
    }

    /// Pack as many jars as the apiary's bulk honey and empty jars allow.
    fn pack_jars(&mut self) {
        let s = self.current_apiary().stores.clone();
        let possible = (s.honey / HONEY_PER_JAR).min(s.jars);
        if possible == 0 {
            self.set_toast(format!(
                "Need {HONEY_PER_JAR} honey + an empty jar per jar packed"
            ));
            return;
        }
        let s = &mut self.current_apiary_mut().stores;
        s.honey -= possible * HONEY_PER_JAR;
        s.jars -= possible;
        s.packed_jars = s.packed_jars.saturating_add(possible);
        self.set_toast(format!("Packed {possible} jar(s) of honey"));
    }

    /// Sell the selected frame's capped honey as cut comb: immediate premium
    /// cash, but the drawn comb goes with it (the cells drop to bare).
    pub fn sell_comb(&mut self) {
        if self.view != ViewMode::Hive {
            return;
        }
        let fi = self.current_hive().selected_frame;
        let n = self.current_hive_mut().sell_comb_frame(fi);
        if n == 0 {
            self.set_toast("No capped honey on this frame to sell");
            return;
        }
        let earned = (n as f32 * self.market.comb).round() as u64;
        self.wallet += earned;
        self.set_toast(format!("Sold frame {} as comb for ${earned}", fi + 1));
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
        let n = self.current_hive_mut().extract_frame(fi);
        if n == 0 {
            self.set_toast("No capped honey on this frame to extract");
            return;
        }
        let s = &mut self.current_apiary_mut().stores;
        s.honey = s.honey.saturating_add(n);
        self.set_toast(format!("Extracted {n} honey from frame {} into bulk", fi + 1));
    }

    /// Sell up to `JAR_SALES_PER_DAY` packed jars from each apiary at the day's
    /// jar price, trickling the premium jar income into the wallet.
    fn sell_packed_jars(&mut self) {
        let price = self.market.jar;
        let mut sold = 0u32;
        let mut earned = 0u64;
        for ap in &mut self.apiaries {
            let n = ap.stores.packed_jars.min(JAR_SALES_PER_DAY);
            if n == 0 {
                continue;
            }
            ap.stores.packed_jars -= n;
            sold += n;
            earned += (n as f32 * price).round() as u64;
        }
        if sold > 0 {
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
                self.current_hive_mut().note(MsgLevel::Info, "Frame move cancelled");
            }
            Some(src) => {
                if self.current_hive_mut().swap_frames(src, sel) {
                    self.current_hive_mut()
                        .note(MsgLevel::Notice, format!("Swapped frame {} with {}", src + 1, sel + 1));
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
            SettingField::Gatherer
            | SettingField::Water
            | SettingField::Scout => self.set_role_frac(field, d * 0.05),
            SettingField::PollenRatio => {
                step(&mut self.current_hive_mut().settings.get_mut(season).pollen_ratio, d * 0.05, 0.0, 1.0)
            }
            SettingField::EggRate => {
                step(&mut self.current_hive_mut().settings.get_mut(season).egg_rate, d * 0.05, 0.0, 1.0)
            }
            SettingField::TargetEmpty => {
                step(&mut self.current_hive_mut().settings.get_mut(season).target_empty, d * 0.05, 0.0, 1.0)
            }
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
        const ORDER: [Season; 4] =
            [Season::Spring, Season::Summer, Season::Autumn, Season::Winter];
        let i = ORDER.iter().position(|&s| s == self.edit_season).unwrap_or(0) as i32;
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
                KeyCode::Char('d') | KeyCode::Char('D')
                | KeyCode::Char('n') | KeyCode::Char('N') => {
                    self.running = false;
                }
                KeyCode::Char('c') | KeyCode::Char('C')
                | KeyCode::Esc | KeyCode::Char('q') => {
                    self.quit_prompt = false;
                }
                _ => {}
            }
            return;
        }
        // The help overlay is modal: the next key simply dismisses it.
        if self.show_help {
            self.show_help = false;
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
