//! The `eframe`/`egui` graphical front-end.
//!
//! This is a thin cartoony *view* over the exact same simulation the terminal
//! UI drives: it owns an [`App`] and advances it with the same time-accumulator
//! tick loop as `main.rs`, then renders it with hexagons instead of characters.
//! No simulation logic lives here.

mod accounts;
mod air;
mod backdrop;
mod bee;
mod breeding;
mod business;
mod cache;
mod colors;
mod comb;
#[cfg(test)]
mod control_tests;
mod flora_art;
mod flower;
mod forage;
mod frame_storage;
mod harvest;
mod hex;
mod incidents;
mod keepers;
mod layout;
mod map_bees;
mod menu;
mod operation;
mod overlay;
mod overview;
mod palette;
mod readiness;
mod records;
mod sprite;
mod stack;
mod staff;
mod summary;
mod terrain;
mod tile_menu;
mod wax;
mod world;
mod yard;

use std::time::Duration;

// std's `Instant` panics in the browser; `web_time` is std's own on native.
use web_time::Instant;

use egui::{Color32, Key, Modifiers, RichText, Vec2, vec2};

use crate::App;
use crate::app::{ShopRow, Speed, ViewMode};
use crate::sim::MsgLevel;
use crate::sim::hex as sim_hex;
use crate::sim::interior::FRAMES_PER_BOX;
use crate::sim::time::{RainKind, Sky, TICKS_PER_DAY};
use crate::units;

/// Overworld zoom limits: the hex centre-to-corner radius in pixels. The floor
/// is deliberately tiny so the player can pull right back and frame the whole
/// Tasmania island at once; the overworld draw loop uses viewport culling plus a
/// level-of-detail stride so that wide view stays cheap despite the huge grid.
const MIN_ZOOM: f32 = 0.3;
const MAX_ZOOM: f32 = 60.0;

/// The stand-in hive index for the split view's nucleus box, which isn't one of
/// the apiary's hives until the split goes ahead.
const SPLIT_NUC: usize = usize::MAX;

/// Does `sky` draw something that moves by itself? Rain streaks fall and
/// snowflakes drift on egui's free-running clock, so those skies need frames
/// even with the sim paused. Fog is a still wash, but it is listed here so the
/// repaint rule stays "any weather the overworld animates".
fn weather_animates(sky: Sky) -> bool {
    matches!(sky, Sky::Snow | Sky::Fog) || sky.rain_kind() != RainKind::None
}

/// The smallest overworld zoom (hex centre-to-corner radius, in pixels) that
/// still frames the whole `w`×`h` world within `avail`, leaving a slim ocean
/// border. World space runs `w·COL_STEP` across and `h` down, and the view
/// scales it by `√3·size` pixels per unit (see [`hex::HexView`]); this returns
/// the largest `size` fitting both axes, trimmed a touch so a little sea shows
/// around the island. It's the zoom-out floor, so you can't pull back past the
/// framed island into an empty sea.
fn fit_zoom(avail: Vec2, w: i32, h: i32) -> f32 {
    let ppu_x = avail.x / (w.max(1) as f32 * sim_hex::COL_STEP);
    let ppu_y = avail.y / h.max(1) as f32;
    (ppu_x.min(ppu_y) / hex::SQRT3 * 0.92).max(0.01)
}

/// Total bees currently on `tile`, summed across every hive in every apiary, so
/// the map hover and forage scene reflect the whole operation rather than just
/// the selected hive.
pub(super) fn bees_on_tile(app: &App, tile: (i32, i32)) -> usize {
    app.apiaries
        .iter()
        .flat_map(|ap| ap.hives.iter())
        .map(|h| h.bees_on_tile(tile))
        .sum()
}

/// Identity seeds of every bee resting on `tile`, pooled across all hives and
/// apiaries, for seating them on blossoms in the forage scene.
pub(super) fn bees_resting(app: &App, tile: (i32, i32)) -> Vec<u64> {
    app.apiaries
        .iter()
        .flat_map(|ap| ap.hives.iter())
        .flat_map(|h| h.bees_resting(tile))
        .collect()
}

/// Foragers on their way to `tile`, pooled across all hives and apiaries, as
/// `(seconds_left, seed)`: wall-clock seconds until each lands at the current
/// game speed (infinite while paused). `sub_tick` is the renderer's fraction
/// toward the next simulation tick. See [`crate::sim::hive::Hive::bees_inbound`].
pub(super) fn bees_inbound(app: &App, tile: (i32, i32), sub_tick: f32) -> Vec<(f32, u64)> {
    let tick = app.clock.tick as f64 + sub_tick as f64;
    let secs_per_tick = app
        .speed
        .tick_interval()
        .map_or(f64::INFINITY, |d| d.as_secs_f64());
    app.apiaries
        .iter()
        .flat_map(|ap| ap.hives.iter())
        .flat_map(|h| h.bees_inbound(tile, tick))
        .map(|(ticks, seed)| {
            // Paused, a bee mid-flight never lands (∞), but one already down is.
            let secs = if ticks <= 0.0 {
                0.0
            } else {
                ticks * secs_per_tick
            };
            (secs as f32, seed)
        })
        .collect()
}

/// Pollen-basket fullness (0..1) of the pollen foragers on or around `tile`,
/// with the flower each load was packed from, keyed by bee seed and pooled
/// across all hives and apiaries.
/// See [`crate::sim::hive::Hive::pollen_loads`].
pub(super) fn pollen_loads(
    app: &App,
    tile: (i32, i32),
) -> std::collections::HashMap<u64, (f32, Option<crate::sim::flora::Species>)> {
    app.apiaries
        .iter()
        .flat_map(|ap| ap.hives.iter())
        .flat_map(|h| h.pollen_loads(tile))
        .map(|(seed, fill, from)| {
            // The flower she actually worked, which the world knows and the
            // bee only points at.
            let species = from
                .and_then(|(x, y)| app.world.flowers(x, y))
                .map(|f| f.species);
            (seed, (fill, species))
        })
        .collect()
}

/// What colour a load of `species` pollen is on a bee's legs, falling back to
/// the everyday gold when nothing is known about where it came from. The table
/// is [`crate::pollen`]'s, so the baskets going past the door and the bread in
/// the comb agree on what a flower's pollen looks like.
pub(super) fn pollen_tint(species: Option<crate::sim::flora::Species>) -> egui::Color32 {
    match species {
        Some(s) => {
            let (r, g, b) = crate::pollen::species_hue(s);
            egui::Color32::from_rgb(r, g, b)
        }
        None => bee::POLLEN_UNKNOWN,
    }
}

/// Which hex view the GUI is currently showing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum GuiView {
    Overworld,
    /// The selected apiary's yard: its hives standing in a row as little box
    /// stacks, with ambient foragers (reached by selecting an apiary marker).
    Yard,
    Comb,
    /// Setting up a split of the selected hive: the parent stack, a comb detail
    /// of the frame being inspected, and the staging controls.
    Split,
    /// The frame bench: every hive in the yard side by side as a side-on stack,
    /// so frames can be dragged from one colony into another.
    Bench,
    /// The forage scene for the selected resource tile (reached with `s` from
    /// the overworld).
    Forage,
    /// The operation dashboard: every colony, listed by what the player
    /// believes is in it (reached with `o` from anywhere).
    Operation,
}

/// How many of a shop row one click buys.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ShopQty {
    One,
    Five,
    Ten,
    /// As many as the wallet can stand.
    Max,
}

impl ShopQty {
    const ALL: [ShopQty; 4] = [ShopQty::One, ShopQty::Five, ShopQty::Ten, ShopQty::Max];

    fn label(self) -> &'static str {
        match self {
            ShopQty::One => "\u{00d7}1",
            ShopQty::Five => "\u{00d7}5",
            ShopQty::Ten => "\u{00d7}10",
            ShopQty::Max => "max",
        }
    }

    /// How many of an item costing `unit_cost` this setting buys with `wallet`
    /// in hand. Rows that sell rather than buy always act once.
    fn count(self, unit_cost: Option<u64>, wallet: u64) -> usize {
        let Some(cost) = unit_cost.filter(|c| *c > 0) else {
            return 1;
        };
        let afford = (wallet / cost) as usize;
        match self {
            ShopQty::One => 1,
            ShopQty::Five => afford.min(5),
            ShopQty::Ten => afford.min(10),
            ShopQty::Max => afford,
        }
    }
}

/// Which part of the shop list a row belongs under.
/// The stores' honey and packed jars by variety ("Leatherwood 4.0 kg, 6
/// jars · Wildflower blend 2.1 kg"), or `None` when there are none.
fn varieties_line(stores: &crate::sim::Stores) -> Option<String> {
    let parts: Vec<String> = crate::sim::Honey::ALL
        .iter()
        .filter_map(|&k| {
            let (honey, jars) = (stores.honey_of(k), stores.jars_of(k));
            let mut bits = Vec::new();
            if honey > 0 {
                bits.push(units::honey_mass(honey as f32));
            }
            if jars > 0 {
                bits.push(format!("{jars} jar{}", if jars == 1 { "" } else { "s" }));
            }
            (!bits.is_empty()).then(|| format!("{} {}", k.name(), bits.join(", ")))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn shop_section(row: ShopRow) -> &'static str {
    match row {
        ShopRow::SellBulk | ShopRow::PackJars => "Selling the crop",
        ShopRow::BuyExtractor | ShopRow::BuyJars => "Equipment",
        ShopRow::Nuc => "Bees",
        ShopRow::Kit(_) => "Hive kits",
        ShopRow::Box(_) | ShopRow::HalfBox(_) | ShopRow::Lid(_) | ShopRow::Floor(_) => "Woodenware",
        ShopRow::Vehicle(_) => "Vehicles",
    }
}

/// A one-shot hive/economy action staged by a status-panel button. The panel is
/// built while holding a read-only borrow of `self.app`, so the button handlers
/// only record the intent here; it is applied (mutating `self.app`) once that
/// borrow is dropped, mirroring how the shop/split buttons are deferred.
/// One colour chip in the comb key, drawn at the height of the line of text
/// beside it so a row of the key reads as a swatch and its name.
fn swatch(ui: &mut egui::Ui, c: crate::comb_palette::Rgb) {
    let h = ui.text_style_height(&egui::TextStyle::Body);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(h * 1.6, h), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 2.0, Color32::from_rgb(c.0, c.1, c.2));
}

/// What the player knows about a hive's queen: where she came from, which
/// line she is of, and how long she has been laying. Her traits stay hidden
/// until there are records to reveal them (ROADMAP §6).
fn queen_label(queen: &crate::sim::Queen, tick: u64) -> String {
    use crate::sim::QueenSource;
    let days = tick.saturating_sub(queen.born) / TICKS_PER_DAY;
    let line = queen.line_tag();
    match queen.source {
        QueenSource::Stock => format!("Stock queen · {days}d"),
        QueenSource::Bought(grade) => format!("{} queen · line {line} · {days}d", grade.name()),
        QueenSource::Wild => format!("Wild queen · line {line} · {days}d"),
        QueenSource::Reared => format!(
            "Reared queen · line {line}, gen {} · {days}d",
            queen.generation
        ),
    }
}

/// Whose drones a queen reared here would mate with. The shares are known;
/// what the drones carry is as hidden as the queens' own traits.
fn drone_pool_label(pool: &crate::sim::drones::DronePool) -> String {
    let pct = |f: f32| (f * 100.0).round() as u32;
    let (own, wild) = (pct(pool.own), pct(pool.wild));
    let unknown = 100u32.saturating_sub(own + wild);
    format!("Local drones: {own}% yours · {wild}% wild · {unknown}% unknown")
}

fn queen_grade_blurb(grade: crate::sim::QueenGrade) -> &'static str {
    match grade {
        crate::sim::QueenGrade::Standard => {
            "An ordinary mated queen. Most are average; some are better, some worse."
        }
        crate::sim::QueenGrade::Select => {
            "From a breeder's selected lines: better on average, and more predictable. \
             Her daughters drift back toward average unless you buy the line in again."
        }
    }
}

enum PanelAction {
    /// Spin the selected frame's honey into the apiary's bulk store.
    Extract,
    /// Sell the selected frame as cut comb.
    SellComb,
    /// Add a full-depth super to the selected hive from stores.
    AddBox,
    /// Add a shallow half super to the selected hive from stores.
    AddHalfBox,
    /// Reclaim the selected hive's empty top box back into stores.
    RemoveBox,
    /// Cycle the material the next box will be built from.
    CycleTier,
    /// Fit the best lids/floors/boxes from stores onto the selected hive.
    Upgrade,
    /// Pick up the selected frame for relocation, or drop a held frame onto it.
    SwapFrame,
    /// Open the save/load/new-game menu.
    OpenMenu,
    /// Switch to the operation dashboard.
    OpenOperation,
    /// Feed the selected hive a pack of syrup.
    Feed,
    /// Give the selected hive a pollen patty.
    Patty,
    /// Buy a queen of this grade for the selected hive.
    BuyQueen(crate::sim::QueenGrade),
    /// Open the colony-settings window.
    OpenSettings,
    /// Open the colony event-log window.
    OpenLog,
    /// Open the comb key.
    OpenLegend,
    OpenCalendar,
    /// Open the hive-moving window.
    OpenMoves,
    /// Open the wild-colonies window.
    OpenWild,
    /// Place or lift the queen excluder above the selected frame's box.
    ToggleExcluder,
    /// Buy and place a new apiary on the cursor tile.
    BuyApiary,
    /// Write the game to the save file.
    Save,
    /// Restore the game from the save file.
    Load,
}

/// The six flat-top hex directions, laid out to match the a/w/e/d/x/z key
/// cluster (with `s` in the centre) rotated to fit the flat-top overworld.
#[derive(Clone, Copy)]
enum HexDir {
    N,
    Ne,
    Se,
    S,
    Sw,
    Nw,
}

/// The neighbouring hex one step in `dir` from `(x, y)`.
///
/// Rather than hand-rolling the odd-column parity, this asks the simulation for
/// the cell's six neighbours and takes whichever lies furthest along the
/// compass direction in world space — so the keys always move the way the map
/// looks, and can never drift out of step with the grid's own geometry.
fn hex_step(x: i32, y: i32, dir: HexDir) -> (i32, i32) {
    let aim = match dir {
        HexDir::N => (0.0, -1.0),
        HexDir::S => (0.0, 1.0),
        HexDir::Ne => (0.866, -0.5),
        HexDir::Se => (0.866, 0.5),
        HexDir::Nw => (-0.866, -0.5),
        HexDir::Sw => (-0.866, 0.5),
    };
    let here = sim_hex::center(x, y);
    sim_hex::neighbors(x, y)
        .into_iter()
        .max_by(|&a, &b| {
            let dot = |n: (i32, i32)| {
                let c = sim_hex::center(n.0, n.1);
                (c.x - here.x) * aim.0 + (c.y - here.y) * aim.1
            };
            dot(a).total_cmp(&dot(b))
        })
        .unwrap_or((x, y))
}

/// The colour and icon a colony message of `level` is shown with, shared by the
/// banner and the log so the two read consistently (and match the TUI's).
fn msg_style(level: MsgLevel) -> (Color32, char) {
    match level {
        MsgLevel::Alert => (Color32::from_rgb(240, 90, 70), '\u{26a0}'),
        MsgLevel::Notice => (Color32::from_rgb(235, 190, 90), '\u{2691}'),
        MsgLevel::Info => (Color32::from_rgb(150, 200, 235), '\u{2139}'),
    }
}

/// The camera position that frames tile `(x, y)` in the middle of the overworld.
///
/// The camera lives in the simulation's continuous hex world space, so a tile
/// has to be converted with [`sim_hex::center`] exactly as the drawing code
/// does. The three places that seat the camera each used to do their own
/// `(x + 0.5, y + 0.5)` instead — the square-grid convention this map was built
/// on before it went hexagonal. Columns are only `COL_STEP` (≈0.866) apart in
/// world space, so that drifted east by about 0.134 of a tile per column: a hive
/// a hundred columns in was framed nearly fourteen tiles from where you were
/// looking, which is why a new game never opened centred on your first hive.
fn cam_on(x: i32, y: i32) -> Vec2 {
    let c = sim_hex::center(x, y);
    vec2(c.x, c.y)
}

/// The eframe application: the simulation plus GUI-only view state.
/// What the player has chosen about how the game is *drawn*.
///
/// Not to be confused with `HiveSettings`, which is how a colony is *run* and
/// is saved with the game. These are preferences about this machine's
/// rendering, so they are deliberately not saved: a game carried to another
/// computer should draw itself the way that computer can.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Settings {
    /// Whether bees below `bee::Lod::Full` are drawn from the sprite sheet
    /// instead of as vector geometry.
    ///
    /// On by default, because a sprite bee is eight to twelve vertices against
    /// a blob's forty and a simple bee's hundred and fifty, and the whole point
    /// of the performance series is that a crowd should be affordable on a weak
    /// machine and in a browser tab.
    ///
    /// It is a switch and not a one-way door for three reasons: it is how the
    /// two drawings are compared side by side, it is what a player on a machine
    /// with a broken texture path falls back to, and it is how the geometry
    /// diagnostic measures what the sheet is actually saving. It is not a fork
    /// in the drawing — the vector path has to exist for `Full` whatever this
    /// says.
    pub bee_sprites: bool,

    /// How hard the overworld's relief shading exaggerates the island's
    /// height, in metres of rise over its whole range.
    ///
    /// A dial rather than a constant because the right answer is partly the
    /// screen's: the measured default reads well here, but a dim panel or a
    /// small window can want more bite, and a player who wants the map flatter
    /// should not need a rebuild to get it. See
    /// [`terrain::DEFAULT_EXAGGERATION`] for where the default comes from and
    /// [`terrain::MAX_EXAGGERATION`] for why the dial stops where it does.
    pub exaggeration: f32,

    /// Whether the overworld colours its ground by terrain or by height.
    ///
    /// See [`terrain::GroundStyle`]. Like the rest of `Settings` this is a
    /// per-machine drawing preference and is not saved with the game.
    pub ground_style: terrain::GroundStyle,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            bee_sprites: true,
            exaggeration: terrain::DEFAULT_EXAGGERATION,
            ground_style: terrain::GroundStyle::default(),
        }
    }
}

#[derive(Clone, Copy)]
struct Skip {
    completed: u64,
    resume: Speed,
}

struct GuiApp {
    app: App,
    view: GuiView,
    /// How this machine draws the game. See [`Settings`].
    settings: Settings,
    /// Overworld hex radius in pixels (zoom).
    world_size: f32,
    /// Smallest overworld zoom that still frames the whole island in the current
    /// viewport (recomputed each frame); the zoom-out floor, so you can't pull
    /// back into an empty sea past the framed island.
    min_zoom: f32,
    /// Tile-space point shown at the centre of the overworld (pan position).
    cam: Vec2,
    /// Cached whole-map raster, blitted instead of hexes when zoomed right out.
    overview: overview::MapOverview,
    /// Cached mip pyramid of the map, so merged hexes show the average of the
    /// country they cover rather than a few tiles sampled out of it.
    summary: summary::MapSummary,
    /// Whether the market / supplies window is open (buy woodenware, sell honey
    /// into the selected apiary). GUI-only; the sim's own `shop_mode` is for the
    /// TUI overlay.
    shop_open: bool,
    /// Whether the colony-settings window is open (per-season role split, egg
    /// rate, forage aim, scout range). GUI-only; mirrors the TUI's settings
    /// screen but with sliders.
    settings_open: bool,
    /// How many of a woodenware row the shop's buy buttons take at once.
    shop_qty: ShopQty,
    /// Whether the colony event-log window is open (the TUI's `L` overlay).
    log_open: bool,
    /// Whether the comb key is open: a swatch and a line of explanation for
    /// every class of cell a frame can hold. GUI-only and deliberately not
    /// saved — it is a help overlay, not game state. The terminal shows its
    /// own key permanently beside the frame grid; the graphical view has no
    /// spare column for one, so it is a window the player raises with `k`.
    legend_open: bool,
    /// Whether the flow calendar is open, and the region it shows (`None`
    /// follows the selected apiary). GUI-only, not saved.
    calendar_open: bool,
    calendar_region: Option<crate::sim::Region>,
    /// The flow calendar, built when first shown and kept until the world
    /// changes: it is derived from the island's flora, which a game never
    /// alters. Keyed by `(World::seed, App::worldgen_count)`.
    calendar: Option<((u32, u32), crate::sim::calendar::FlowCalendar)>,
    /// The hive-moving window and its half-made booking: which apiary's hives
    /// the ticks belong to, the ticks, the vehicle and the destination.
    moves_open: bool,
    wild_open: bool,
    /// The map's tile menu, while one is open.
    tile_menu: Option<tile_menu::TileMenu>,
    move_pick: (usize, Vec<bool>),
    move_vehicle: usize,
    move_to: Option<usize>,
    /// Whether the help window is open: the view's keys and the game-wide ones.
    /// It replaced a permanent 220 px column of key hints, most of which the
    /// player stops reading after the first hour, so the space goes to the
    /// picture instead and F1 (or the top bar's `?`) brings the keys back.
    /// GUI-only and deliberately not saved.
    help_open: bool,
    /// Whether the About dialog — the game's data-source credits — is open.
    ///
    /// This is where the landscape data's licence obligations are actually
    /// discharged (see [`crate::credits`]): Copernicus Article 6(a) requires
    /// informing the General Public, and the General Public is the player,
    /// not a developer reading a doc comment. GUI-only and never saved.
    about_open: bool,
    /// Whether the right-hand status panel is expanded. Collapsed it is a thin
    /// bar with a `«` on it, which at the 900 px minimum window width is the
    /// difference between a cramped view and a usable one. GUI-only.
    status_open: bool,
    keepers_open: bool,
    keeper_section: keepers::KeeperSection,
    harvest: Option<crate::app::keepers::Assignment>,
    stored_harvest: Option<(usize, u64)>,
    stored_discard: Option<(usize, u64)>,
    pending_work: Option<crate::app::keepers::Assignment>,
    /// Completion counter at the start of an explicit, interruptible skip.
    skipping: Option<Skip>,
    /// The save/load/new-game menu (Esc on the overworld, or F10).
    menu: menu::GameMenu,
    /// Whether the save-before-quitting prompt is up. Set when the window
    /// manager asks us to close; the close is cancelled until the player picks
    /// an option, mirroring the TUI's quit prompt.
    quit_prompt: bool,
    /// Set once the player has answered the quit prompt, so the close request we
    /// then send through isn't intercepted a second time.
    quitting: bool,
    /// The split-a-hive staging state (used by the [`GuiView::Split`] view):
    /// which of the selected hive's frames hangs in each slot of the new
    /// nucleus box, and whether to buy it a laying queen.
    split_slots: [Option<usize>; FRAMES_PER_BOX],
    split_buy_queen: bool,
    split_queen_grade: crate::sim::QueenGrade,
    last: Instant,
    acc: Duration,
    /// The last sub-tick fraction worked out while running. Held across a pause
    /// so paused motion freezes where it stands; see [`Self::sub_tick`].
    sub: f32,
    /// The `App::worldgen_count` last reported, so each new world's
    /// generation time is logged once.
    reported_worldgen: u32,
    /// Whether the first frame has been reported yet (startup timing).
    first_frame_done: bool,
}

impl GuiApp {
    fn new() -> Self {
        let started = Instant::now();
        let app = App::new();
        dev_log(&format!(
            "Startup: new game built in {:.0} ms",
            started.elapsed().as_secs_f64() * 1000.0
        ));
        Self::with_app(app)
    }

    /// Wrap an existing game in a fresh shell. Tests build a small procedural
    /// world this way instead of paying for the whole Tasmania map.
    fn with_app(mut app: App) -> Self {
        app.running = true;
        app.speed = Speed::X1;
        app.business_systems_enabled = true;
        // Start the camera centred on the first apiary (fall back to the hive).
        let (fx, fy) = app
            .apiaries
            .first()
            .map(|a| a.pos)
            .unwrap_or(app.world.hive_pos);
        Self {
            app,
            view: GuiView::Overworld,
            settings: Settings::default(),
            world_size: 12.0,
            min_zoom: MIN_ZOOM,
            cam: cam_on(fx, fy),
            overview: overview::MapOverview::new(),
            summary: summary::MapSummary::new(),
            menu: menu::GameMenu::default(),
            shop_qty: ShopQty::One,
            shop_open: false,
            settings_open: false,
            log_open: false,
            legend_open: false,
            calendar_open: false,
            calendar_region: None,
            moves_open: false,
            wild_open: false,
            tile_menu: None,
            move_pick: (0, Vec::new()),
            move_vehicle: 0,
            move_to: None,
            calendar: None,
            help_open: false,
            about_open: false,
            status_open: true,
            keepers_open: false,
            keeper_section: keepers::KeeperSection::default(),
            skipping: None,
            harvest: None,
            stored_harvest: None,
            stored_discard: None,
            pending_work: None,
            quit_prompt: false,
            quitting: false,
            split_slots: [None; FRAMES_PER_BOX],
            split_buy_queen: false,
            split_queen_grade: crate::sim::QueenGrade::Standard,
            last: Instant::now(),
            acc: Duration::ZERO,
            sub: 0.0,
            reported_worldgen: 0,
            first_frame_done: false,
        }
    }

    /// Log (and toast) how long each newly generated world took to build,
    /// and, once, how long the first frame took to arrive.
    fn report_timings(&mut self) {
        if self.reported_worldgen != self.app.worldgen_count {
            self.reported_worldgen = self.app.worldgen_count;
            let msg = format!(
                "World generated in {:.0} ms ({}\u{d7}{} tiles)",
                self.app.worldgen_ms, self.app.world.w, self.app.world.h
            );
            dev_log(&msg);
            self.app.set_toast(msg);
        }
        if !self.first_frame_done {
            self.first_frame_done = true;
            #[cfg(target_arch = "wasm32")]
            if let Some(perf) = web_sys::window().and_then(|w| w.performance()) {
                dev_log(&format!(
                    "Startup: first frame {:.0} ms after page load",
                    perf.now()
                ));
            }
        }
    }

    /// Advance the simulation by wall-clock time, mirroring `main.rs`'s loop:
    /// step at the current speed's cadence, capped per frame so a hitch can't
    /// spiral into a flood of catch-up ticks.
    ///
    /// The cap matters more than it looks. Opening the comb view builds the
    /// hall's whole crowd in one go, which makes that frame a long one; the
    /// time it took used to go straight into the accumulator and get spent as
    /// *simulated* time on the next frame, so the hive visibly ran fast for a
    /// moment every single time you looked inside it. A frame that overran is
    /// not time the colony lived through, so it is dropped rather than caught
    /// up on.
    fn drive(&mut self) {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last);
        self.last = now;

        // Keep the sim's view in sync so interior animation only runs when the
        // comb is on screen (matches the TUI's gating).
        self.app.view = match self.view {
            GuiView::Comb | GuiView::Split => ViewMode::Hive,
            GuiView::Yard | GuiView::Bench => ViewMode::Apiary,
            GuiView::Overworld | GuiView::Forage => ViewMode::Overworld,
            GuiView::Operation => ViewMode::Operation,
        };
        // Which yards are on screen, for the simulation's level of detail
        // (ROADMAP §3). The map works its own set out as it draws; the forage
        // scene watches every yard whose bees could be on its tile; an open
        // hive is detailed whatever this says.
        match self.view {
            GuiView::Yard | GuiView::Bench => {
                self.app.watched = Some(vec![self.app.sel_apiary]);
            }
            GuiView::Comb | GuiView::Split | GuiView::Operation => {
                self.app.watched = Some(Vec::new());
            }
            GuiView::Forage => {
                let tile = self.app.resource_tile.unwrap_or(self.app.cursor);
                let near = (self.app.apiaries.iter().enumerate())
                    .filter(|(_, ap)| sim_hex::distance(ap.pos, tile) <= world::WATCH_RANGE_TILES)
                    .map(|(i, _)| i)
                    .collect();
                self.app.watched = Some(near);
            }
            GuiView::Overworld => {
                if self.app.watched.is_none() {
                    self.app.watched = Some(Vec::new());
                }
            }
        }

        if self.skipping.is_some() && self.app.speed != Speed::Paused {
            self.run_skip();
            self.acc = Duration::ZERO;
            return;
        }

        let Some(per) = self.app.speed.tick_interval() else {
            // Paused: `self.sub` keeps whatever it last held, so everything the
            // renderer interpolates stops where it stands instead of being
            // yanked back to the last whole tick.
            return;
        };
        // Most ticks one frame may run: enough that the speed keeps up on a
        // slow display, but far too few to spend a hitch's worth of backlog.
        // The backlog itself is clamped to the same budget, so a long stall is
        // dropped rather than replayed.
        let budget = self.app.speed.catch_up_budget();
        self.acc += elapsed.min(per * budget);
        let mut steps = 0;
        while self.acc >= per && steps < budget {
            self.app.tick();
            self.acc -= per;
            steps += 1;
            if self.app.speed == Speed::Paused {
                self.acc = Duration::ZERO;
                break;
            }
        }
        // Drop any backlog beyond the per-frame budget.
        if self.acc > per {
            self.acc = Duration::ZERO;
        }
        self.sub = (self.acc.as_secs_f64() / per.as_secs_f64()).clamp(0.0, 1.0) as f32;
        // Autosave once when a new season rolls over, exactly as `main.rs` does
        // for the terminal build (kept out of `tick()` so it can't race).
        if self.app.should_autosave() {
            self.app.autosave();
        }
    }

    fn start_skip(&mut self) {
        if !self.app.workforce.any_busy() {
            return;
        }
        self.skipping = Some(Skip {
            completed: self.app.workforce.completed,
            resume: self.app.speed,
        });
        if self.app.speed == Speed::Paused {
            self.app.toggle_pause();
        }
        self.acc = Duration::ZERO;
    }

    fn choose_speed(&mut self, speed: Speed) {
        self.skipping = None;
        if speed == Speed::Paused && self.app.speed != Speed::Paused {
            self.app.toggle_pause();
        } else {
            self.app.speed = speed;
        }
        self.acc = Duration::ZERO;
    }

    fn toggle_pause(&mut self) {
        if self.skipping.is_some() {
            self.choose_speed(Speed::Paused);
        } else {
            self.app.toggle_pause();
            self.acc = Duration::ZERO;
        }
    }

    fn run_skip(&mut self) {
        const BUDGET: Duration = Duration::from_millis(8);

        let Some(skip) = self.skipping else { return };
        let started = Instant::now();
        while skip.completed == self.app.workforce.completed
            && self.app.workforce.any_busy()
            && self.app.speed != Speed::Paused
        {
            self.app.tick();
            // Checked after the tick, so one tick always happens however slow
            // it is: a budget that could run nothing would never finish.
            if started.elapsed() >= BUDGET {
                break;
            }
        }
        if skip.completed != self.app.workforce.completed
            || !self.app.workforce.any_busy()
            || self.app.speed == Speed::Paused
        {
            self.skipping = None;
            if self.app.speed != Speed::Paused {
                self.app.speed = skip.resume;
            }
            self.acc = Duration::ZERO;
        }
        if self.app.should_autosave() {
            self.app.autosave();
        }
    }

    fn start_inspection(&mut self, ai: usize, hi: usize) {
        self.app
            .queue_work(ai, hi, crate::app::keepers::Work::Inspect);
    }

    /// Inspect whichever colony the dashboard cursor is on. The graphical
    /// counterpart of [`App::inspect_selected`], which blocks.
    fn inspect_selected(&mut self) {
        if let Some(&(ai, hi)) = self.app.colonies().get(self.app.op_sel) {
            self.start_inspection(ai, hi);
        }
    }

    fn queue_selected(&mut self, work: crate::app::keepers::Work) {
        if matches!(
            work,
            crate::app::keepers::Work::Upgrade
                | crate::app::keepers::Work::AddBox { .. }
                | crate::app::keepers::Work::Pack
        ) {
            self.plan_work(self.app.sel_apiary, self.app.sel_hive, work);
            return;
        }
        self.app
            .queue_work(self.app.sel_apiary, self.app.sel_hive, work);
    }

    fn queue_dashboard(&mut self, work: crate::app::keepers::Work) {
        if let Some(&(ai, hi)) = self.app.colonies().get(self.app.op_sel) {
            self.app.queue_work(ai, hi, work);
        }
    }

    /// Ask for the next frame, but only when something can actually change.
    ///
    /// The old unconditional `request_repaint()` redrew at the display's full
    /// refresh rate forever, so a paused comb full of bees burned CPU for a
    /// picture that never moved. egui still wakes itself on input, so this only
    /// has to cover animation that runs on its own:
    ///
    /// * while the sim runs, every frame — motion is interpolated between ticks;
    /// * paused, the views whose animation is driven by wall-clock time rather
    ///   than the sim clock: the overworld's weather and the forage scene's sway
    ///   and native pollinators. ~30 fps is plenty for both;
    /// * otherwise just in time for a toast or banner to fade.
    fn schedule_repaint(&self, ctx: &egui::Context) {
        /// Frame interval for decorative wall-clock animation while paused.
        const ANIM_FRAME: Duration = Duration::from_millis(33);

        // A job in progress needs every frame it can get: the ticks are run on
        // them, so stopping asking for frames would stop the trip dead.
        if self.skipping.is_some() && self.app.speed != Speed::Paused {
            ctx.request_repaint();
            return;
        }
        if self.app.speed != Speed::Paused {
            ctx.request_repaint();
            return;
        }
        let wall_clock_anim = match self.view {
            GuiView::Forage => true,
            GuiView::Overworld => weather_animates(self.app.weather().sky),
            // The yard draws weather too, but off the sim clock, so it freezes
            // with everything else while paused.
            GuiView::Yard
            | GuiView::Comb
            | GuiView::Bench
            | GuiView::Split
            | GuiView::Operation => false,
        };
        if wall_clock_anim {
            ctx.request_repaint_after(ANIM_FRAME);
        } else if let Some(left) = self.app.notice_expiry() {
            ctx.request_repaint_after(left);
        }
    }

    /// Restore the last save, then re-seat the GUI's own view state on it: the
    /// loaded game has its own selected apiary and map cursor, and `App` knows
    /// nothing about the GUI's camera or which hex view is open, so without this
    /// a load can leave you staring at empty sea or at a hive that isn't the one
    /// the save selected.
    fn load_game(&mut self) {
        self.load_game_in(std::path::Path::new("."));
    }

    fn load_game_in(&mut self, dir: &std::path::Path) {
        self.app.load_from_slot_in(crate::app::SaveSlot::Quick, dir);
        self.harvest = None;
        self.stored_harvest = None;
        self.stored_discard = None;
        self.pending_work = None;
        self.skipping = None;
        self.view = GuiView::Overworld;
        self.shop_open = false;
        self.settings_open = false;
        self.split_slots = [None; FRAMES_PER_BOX];
        self.split_buy_queen = false;
        let (fx, fy) = self
            .app
            .apiaries
            .get(self.app.sel_apiary)
            .map(|a| a.pos)
            .unwrap_or(self.app.cursor);
        self.cam = cam_on(fx, fy);
        self.acc = Duration::ZERO;
        self.sub = 0.0;
    }

    /// How far (0..1) the wall clock has advanced from the last simulation tick
    /// toward the next, so the renderer can interpolate motion smoothly between
    /// ticks.
    ///
    /// Pausing *holds* the last value rather than returning zero. Zeroing it
    /// rewound every interpolated bee to the last whole tick, so pausing made
    /// the whole yard and comb visibly jump backwards.
    fn sub_tick(&self) -> f32 {
        self.sub
    }

    /// Ticks since the game began plus the renderer's fraction of the current
    /// one — the single clock every animated view is drawn from, so the comb
    /// and the frame stack beside it can never disagree about where the queen
    /// is. See [`comb::draw_comb`], which builds the same value.
    fn anim_time(&self) -> f64 {
        self.app.clock.tick as f64 + self.sub_tick() as f64
    }

    /// Read keyboard shortcuts. GUI input drives the public `App` state directly
    /// rather than going through the crossterm-flavoured `App::on_key`.
    fn handle_input(&mut self, ctx: &egui::Context) {
        let (mut dx, mut dy) = (0, 0);
        let mut toggle_pause = false;
        let mut switch_view = false;
        let mut speed_pick: Option<Speed> = None;
        let mut hex_move: Option<HexDir> = None;
        let mut toggle_forage = false;
        let mut close_forage = false;
        // Ctrl+S / Ctrl+O quick save/load, consumed first so the plain S and O
        // bindings below don't fire too. They are the only quick-save keys in
        // the browser, where F5 reloads the page (eframe rightly lets it).
        let (mut save, mut load) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::S),
                i.consume_key(Modifiers::COMMAND, Key::O),
            )
        });
        // A key press belongs either to a focused widget or to the game, never
        // to both. egui keeps Tab for focus navigation and then "clicks" the
        // focused widget on Space or Enter — which are game keys too — so while
        // anything holds focus the game ignores the letter, Space and Enter
        // bindings and lets the widget have them. Ctrl+S / Ctrl+O are already
        // consumed above: quick save/load is harmless with a widget focused.
        let widget_focus = ctx.memory(|m| m.focused().is_some());
        let mut toggle_log = false;
        let mut toggle_legend = false;
        let mut toggle_bench = false;
        let mut open_menu = false;
        let mut toggle_operation = false;
        let mut op_inspect = false;
        let mut op_feed = false;
        let mut op_patty = false;
        let mut toggle_help = false;
        let mut toggle_keepers = false;
        let mut repeat_work = false;
        let mut keeper_delta = 0;

        ctx.input(|i| {
            // Every key a focused egui widget can legitimately take is the
            // widget's alone: the arrows (a focused `Slider` or `DragValue`
            // drags on them), the letters, Space and Enter (which "click" the
            // focused widget), and the digits and +/- a slider's value turns
            // into a text field for. Only the function keys, which no widget
            // consumes, and Escape (handled below) stay live.
            if !widget_focus {
                if i.key_pressed(Key::ArrowLeft) {
                    dx -= 1;
                }
                if i.key_pressed(Key::ArrowRight) {
                    dx += 1;
                }
                if i.key_pressed(Key::ArrowUp) {
                    dy -= 1;
                }
                if i.key_pressed(Key::ArrowDown) {
                    dy += 1;
                }
                // Hex-shaped movement cluster (s in the centre), rotated to fit
                // the flat-top overworld: w=N, e=NE, d=SE, x=S, z=SW, a=NW.
                if i.key_pressed(Key::W) {
                    hex_move = Some(HexDir::N);
                }
                if i.key_pressed(Key::E) {
                    hex_move = Some(HexDir::Ne);
                }
                if i.key_pressed(Key::D) {
                    hex_move = Some(HexDir::Se);
                }
                if i.key_pressed(Key::X) {
                    hex_move = Some(HexDir::S);
                }
                if i.key_pressed(Key::Z) {
                    hex_move = Some(HexDir::Sw);
                }
                if i.key_pressed(Key::A) {
                    hex_move = Some(HexDir::Nw);
                }
                if i.key_pressed(Key::S) || i.key_pressed(Key::Enter) {
                    toggle_forage = true;
                }
                if i.key_pressed(Key::Space) {
                    toggle_pause = true;
                }
                // `v` drills toward the comb and back out to the map. Tab is
                // left to egui, which uses it to walk keyboard focus.
                if i.key_pressed(Key::V) {
                    switch_view = true;
                }
                if i.key_pressed(Key::L) {
                    toggle_log = true;
                }
                // `k` for the comb key. Free in both front-ends, and next to
                // `l` so the two help overlays sit together under one hand.
                if i.key_pressed(Key::K) {
                    toggle_legend = true;
                }
                // `b` opens the frame bench, where the yard's hives stand side
                // by side and frames can be dragged between them.
                if i.key_pressed(Key::B) {
                    toggle_bench = true;
                }
                // The operation dashboard, and its verbs: go and inspect the
                // colony under the cursor, or feed it syrup or a pollen patty.
                if i.key_pressed(Key::O) {
                    toggle_operation = true;
                }
                if i.key_pressed(Key::I) {
                    op_inspect = true;
                }
                if i.key_pressed(Key::F) {
                    op_feed = true;
                }
                if i.key_pressed(Key::P) {
                    op_patty = true;
                }
                toggle_keepers = i.key_pressed(Key::J);
                repeat_work = i.key_pressed(Key::R);
                keeper_delta =
                    i32::from(i.key_pressed(Key::Period)) - i32::from(i.key_pressed(Key::Comma));
                if i.key_pressed(Key::Num1) {
                    speed_pick = Some(Speed::X1);
                }
                if i.key_pressed(Key::Num2) {
                    speed_pick = Some(Speed::X2);
                }
                if i.key_pressed(Key::Num3) {
                    speed_pick = Some(Speed::X4);
                }
                if i.key_pressed(Key::Num4) {
                    speed_pick = Some(Speed::X8);
                }
                if i.key_pressed(Key::Num5) {
                    speed_pick = Some(Speed::X16);
                }
                if i.key_pressed(Key::Num6) {
                    speed_pick = Some(Speed::X32);
                }
                if i.key_pressed(Key::Num7) {
                    speed_pick = Some(Speed::X64);
                }
                if i.key_pressed(Key::Num8) {
                    speed_pick = Some(Speed::X256);
                }
                if i.key_pressed(Key::Equals) || i.key_pressed(Key::Plus) {
                    self.world_size = (self.world_size * 1.15).clamp(self.min_zoom, MAX_ZOOM);
                }
                if i.key_pressed(Key::Minus) {
                    self.world_size = (self.world_size / 1.15).clamp(self.min_zoom, MAX_ZOOM);
                }
            }
            if i.key_pressed(Key::Escape) {
                close_forage = true;
            }
            // Save/load, matching the TUI's F5/F9.
            if !cfg!(target_arch = "wasm32") && i.key_pressed(Key::F5) {
                save = true;
            }
            if !cfg!(target_arch = "wasm32") && i.key_pressed(Key::F9) {
                load = true;
            }
            if i.key_pressed(Key::F10) {
                open_menu = true;
            }
            // F1 is the help, and like the other function keys it is live even
            // while a widget holds the focus: no egui widget consumes it, so
            // there is nothing to take it from.
            if i.key_pressed(Key::F1) {
                toggle_help = true;
            }
        });

        // The quit prompt owns the keyboard until it is answered.
        if self.quit_prompt {
            return;
        }

        // Escape with a widget focused does one thing only: give the focus back,
        // so the next Escape reaches the game.
        if widget_focus && close_forage {
            close_forage = false;
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }

        if save {
            self.app.save_game();
        }
        if load {
            self.load_game();
        }
        // `L` toggles the colony log, but only when no other window already owns
        // the keyboard — otherwise it would open behind the shop or settings.
        if toggle_log && !self.shop_open && !self.settings_open {
            self.log_open = !self.log_open;
        }
        // Same guard as the log: the key window must not open behind a window
        // that already owns the keyboard.
        if toggle_legend && !self.shop_open && !self.settings_open {
            self.legend_open = !self.legend_open;
        }
        // And the same for the help: F1 behind the shop would be a window
        // nobody can read.
        if toggle_help && !self.shop_open && !self.settings_open {
            self.help_open = !self.help_open;
        }

        // Modal windows swallow map/view navigation so keys and clicks belong to
        // the window, and Escape closes the topmost one instead of stepping the
        // view behind it. Pause and speed stay live so the sim can be held (or
        // run on) while a window is open.
        // The game menu handles its own keys (Escape backs out of it), and it
        // sits over everything, so nothing else reads the keyboard while it's up.
        if self.menu.open {
            if toggle_pause {
                self.toggle_pause();
            }
            return;
        }
        if self.harvest.is_some()
            || self.stored_harvest.is_some()
            || self.stored_discard.is_some()
            || self.pending_work.is_some()
        {
            if close_forage {
                self.harvest = None;
                self.stored_harvest = None;
                self.stored_discard = None;
                self.pending_work = None;
            }
            if toggle_pause {
                self.toggle_pause();
            }
            if let Some(s) = speed_pick {
                self.choose_speed(s);
            }
            return;
        }
        let modal = if self.shop_open {
            Some(&mut self.shop_open)
        } else if self.settings_open {
            Some(&mut self.settings_open)
        } else if self.log_open {
            Some(&mut self.log_open)
        } else {
            None
        };
        if let Some(open) = modal {
            if close_forage {
                *open = false;
            }
            if toggle_pause {
                self.toggle_pause();
            }
            if let Some(s) = speed_pick {
                self.choose_speed(s);
            }
            return;
        }

        // Escape on the overworld — where there is no view to step back out to —
        // opens the game menu, the way Escape does in most games. F10 opens it
        // from anywhere.
        if open_menu || (close_forage && self.view == GuiView::Overworld) {
            // `Menu::show` runs later in this same frame and backs out of the
            // menu on Escape. Without taking the press off the queue, the very
            // keystroke that opened the menu closed it again at the end of the
            // same frame, so it flashed up for exactly one frame and vanished.
            if close_forage {
                ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            }
            self.menu.open();
            return;
        }

        // `b` swings the yard's hives onto the frame bench and back again. It
        // needs a yard to work in, so it is ignored out on the map.
        if toggle_keepers {
            self.keepers_open = !self.keepers_open;
        }
        if repeat_work {
            self.app.repeat_work();
        }
        if keeper_delta != 0 {
            let n = self.app.workforce.keepers.len() as i32;
            self.app.workforce.selected =
                (self.app.workforce.selected as i32 + keeper_delta).rem_euclid(n) as usize;
        }
        if toggle_bench {
            self.view = match self.view {
                GuiView::Bench => GuiView::Yard,
                GuiView::Yard | GuiView::Comb => GuiView::Bench,
                other => other,
            };
        }
        if toggle_operation {
            self.view = if self.view == GuiView::Operation {
                GuiView::Overworld
            } else {
                let n = self.app.colonies().len();
                self.app.op_sel = self.app.op_sel.min(n.saturating_sub(1));
                GuiView::Operation
            };
        }
        if self.view == GuiView::Operation {
            if op_inspect {
                self.inspect_selected();
            }
            if op_feed {
                self.queue_dashboard(crate::app::keepers::Work::Feed);
            }
            if op_patty {
                self.queue_dashboard(crate::app::keepers::Work::Patty);
            }
        } else if matches!(self.view, GuiView::Yard | GuiView::Comb | GuiView::Bench) {
            if op_inspect {
                self.queue_selected(crate::app::keepers::Work::Inspect);
            }
            if op_feed {
                self.queue_selected(crate::app::keepers::Work::Feed);
            }
            if op_patty {
                self.queue_selected(crate::app::keepers::Work::Patty);
            }
        }
        if switch_view {
            // `v` drills toward the comb and back out to the map (the split and
            // bench views are entered from their own buttons, not the V cycle).
            match self.view {
                GuiView::Overworld | GuiView::Forage | GuiView::Yard => {
                    self.enter_hive(self.app.sel_apiary, self.app.sel_hive, GuiView::Comb)
                }
                GuiView::Comb | GuiView::Operation => self.view = GuiView::Overworld,
                GuiView::Bench | GuiView::Split => {}
            }
        }
        // `s` / Enter drill inward, Esc steps back out. On the overworld they act
        // on the cursor tile: open the apiary's yard if one sits there, else its
        // forage scene. In the yard they open the selected hive's comb; in the
        // forage scene or yard they (and Esc) return outward.
        match self.view {
            GuiView::Overworld if toggle_forage => {
                if let Some(ai) = self
                    .app
                    .apiaries
                    .iter()
                    .position(|a| a.pos == self.app.cursor)
                {
                    self.app.sel_apiary = ai;
                    let hives = self.app.apiaries[ai].hives.len();
                    self.app.sel_hive = self.app.sel_hive.min(hives.saturating_sub(1));
                    self.view = GuiView::Yard;
                } else {
                    self.app.resource_tile = Some(self.app.cursor);
                    self.view = GuiView::Forage;
                }
            }
            GuiView::Yard if toggle_forage => {
                self.enter_hive(self.app.sel_apiary, self.app.sel_hive, GuiView::Comb);
            }
            GuiView::Yard if close_forage => self.view = GuiView::Overworld,
            GuiView::Comb if close_forage => self.view = GuiView::Yard,
            GuiView::Bench if close_forage => self.view = GuiView::Yard,
            GuiView::Split if close_forage => self.view = GuiView::Yard,
            GuiView::Forage if toggle_forage || close_forage => {
                self.view = GuiView::Overworld;
            }
            GuiView::Operation if toggle_forage => self.open_colony(self.app.op_sel),
            GuiView::Operation if close_forage => self.view = GuiView::Overworld,
            _ => {}
        }
        if toggle_pause {
            self.toggle_pause();
        }
        if let Some(s) = speed_pick {
            self.choose_speed(s);
        }

        if self.view == GuiView::Overworld
            && let Some(dir) = hex_move
        {
            let (nx, ny) = hex_step(self.app.cursor.0, self.app.cursor.1, dir);
            self.app.cursor = (
                nx.clamp(0, self.app.world.w - 1),
                ny.clamp(0, self.app.world.h - 1),
            );
        }

        if dx != 0 || dy != 0 {
            match self.view {
                // The stack is drawn bottom-up, so screen-up must climb toward
                // the supers: the frame selector counts `dy > 0` as up the
                // stack, the opposite of the screen's downward-growing y.
                GuiView::Comb | GuiView::Split => {
                    self.app.current_hive_mut().select_frame_dir(dx, -dy)
                }
                GuiView::Yard | GuiView::Bench => {
                    let hives = self.app.apiaries[self.app.sel_apiary].hives.len();
                    if hives > 0 {
                        let sel = self.app.sel_hive as i32 + dx;
                        self.select_hive(sel.clamp(0, hives as i32 - 1) as usize);
                    }
                }
                GuiView::Overworld => {
                    let nx = (self.app.cursor.0 + dx).clamp(0, self.app.world.w - 1);
                    let ny = (self.app.cursor.1 + dy).clamp(0, self.app.world.h - 1);
                    self.app.cursor = (nx, ny);
                }
                GuiView::Forage => {}
                GuiView::Operation => {
                    let n = self.app.colonies().len();
                    let sel = self.app.op_sel as i32 + dy;
                    self.app.op_sel = sel.clamp(0, n.saturating_sub(1) as i32) as usize;
                }
            }
        }
    }

    /// The one way into a hive's interior: select it, start its in-hive
    /// animation from a clean baseline, and open `view` on it. A yard with no
    /// hives in it is left alone, since there is nothing to go inside.
    ///
    /// The reset is the point. The animation is a snapshot diff — `stage_work`
    /// compares the viewed frame against the last look and walks a bee onto
    /// every cell that has changed — and the snapshot is only taken while the
    /// hive is open. Walk away for a season and come back and the snapshot is
    /// a season old, so every egg laid while you were away is judged against
    /// it: the brood nest shows as empty comb until the queen has toured the
    /// whole frame laying them again, which runs up against her backlog cap
    /// and can take hundreds of ticks. The resident crowd is stale in the same
    /// way, and all of it sets off on the one tick.
    ///
    /// The terminal front-end has always done this on Enter (see
    /// `App::on_key`); the graphical one never did, so every one of its ways
    /// in — the Tab cycle, `s`/Enter in the yard, a click on a yard hive, the
    /// operation dashboard, the split view — comes through here instead.
    fn enter_hive(&mut self, apiary: usize, hive: usize, view: GuiView) {
        let Some(hives) = self.app.apiaries.get(apiary).map(|a| a.hives.len()) else {
            return;
        };
        if hives == 0 {
            return;
        }
        self.app.sel_apiary = apiary;
        self.app.sel_hive = hive.min(hives - 1);
        self.app.current_hive_mut().reset_interior_anim();
        self.view = view;
    }

    /// Bring another hive of the current yard into view without changing which
    /// view that is: the arrow keys in the yard and on the bench, and a click
    /// on a frame belonging to a different colony.
    ///
    /// Switching colony is going inside a different hive, so it starts that
    /// one's animation afresh for the same reasons [`Self::enter_hive`] does —
    /// but only when the hive actually changes, so that clicking about within
    /// one hive's own stack doesn't restart its crowd every time.
    fn select_hive(&mut self, hive: usize) {
        let hives = self.app.current_apiary().hives.len();
        if hives == 0 {
            return;
        }
        let hive = hive.min(hives - 1);
        if hive != self.app.sel_hive {
            self.app.sel_hive = hive;
            self.app.current_hive_mut().reset_interior_anim();
        }
    }

    /// Open the comb of the dashboard's `i`th colony.
    fn open_colony(&mut self, i: usize) {
        if let Some(&(ai, hi)) = self.app.colonies().get(i) {
            self.app.op_sel = i;
            self.app.cursor = self.app.apiaries[ai].pos;
            self.enter_hive(ai, hi, GuiView::Comb);
        }
    }

    /// The top bar: where the game is in its year and its day, what the
    /// weather is doing over the selected yard, what the books look like, and
    /// the time controls.
    ///
    /// Speed used to be keyboard-only (Space and 1–5), which is no use at all
    /// on a touch screen and awkward in the browser, so every control here is
    /// clickable. ⏸ goes through [`App::toggle_pause`] rather than setting
    /// `Paused` directly, so unpausing returns to the speed the player chose.
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        // Everything read off the game is formatted first: the row's closure
        // takes `self` mutably to act on the clicks.
        let clock = &self.app.clock;
        let (hh, mm) = clock.hhmm();
        let when = format!(
            "{} · day {} · {hh:02}:{mm:02}",
            clock.month().name(),
            clock.day_of_month() + 1,
        );
        let season = format!(
            "{} · daylight {:.0}%",
            clock.season().name(),
            clock.light() * 100.0
        );
        let sky = self.app.apiaries.get(self.app.sel_apiary).map(|ap| {
            let temp = ap.weather.temperature(&self.app.clock);
            format!(
                "{} · {} · {}",
                ap.region().name(),
                ap.weather.sky.name(),
                units::fmt_temp_c(temp)
            )
        });

        ui.horizontal_wrapped(|ui| {
            // The time controls. ⏸ is a toggle, the multipliers are a
            // one-of-eight pick, and each shows which one the game is on.
            if ui
                .selectable_label(self.app.speed == Speed::Paused, "\u{23f8}")
                .on_hover_text("Pause / resume (Space)")
                .clicked()
            {
                self.toggle_pause();
            }
            for (i, speed) in [
                Speed::X1,
                Speed::X2,
                Speed::X4,
                Speed::X8,
                Speed::X16,
                Speed::X32,
                Speed::X64,
                Speed::X256,
            ]
            .into_iter()
            .enumerate()
            {
                let label = format!("{}\u{d7}", speed.label().trim_end_matches('x'));
                if ui
                    .selectable_label(self.app.speed == speed, label)
                    .on_hover_text(format!("Speed {} (key {})", speed.label(), i + 1))
                    .clicked()
                {
                    self.choose_speed(speed);
                }
            }
            ui.separator();
            if ui.button("Keepers").clicked() {
                self.keepers_open = !self.keepers_open;
            }
            let skipping = self.skipping.is_some();
            let skip = ui.add_enabled(
                skipping || self.app.workforce.any_busy(),
                egui::Button::new(if skipping {
                    "Stop skip"
                } else {
                    "Next completion"
                })
                .min_size(vec2(120.0, ui.spacing().interact_size.y)),
            ).on_hover_text("Advance to the next completion from any keeper, even with idle colleagues. Returns to pause if started paused; otherwise resumes the starting speed. Stop skip pauses.");
            if skipping {
                if skip.clicked() {
                    self.choose_speed(Speed::Paused);
                }
            } else if skip.clicked() {
                self.start_skip();
            }
            if ui
                .button("?")
                .on_hover_text("Keys and what this view does (F1)")
                .clicked()
            {
                self.help_open = !self.help_open;
            }
        });
        egui::ScrollArea::horizontal()
            .id_salt("timebar_books")
            .max_height(ui.text_style_height(&egui::TextStyle::Body) + 4.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(when)
                            .strong()
                            .color(colors::readable(ui, Color32::from_rgb(240, 210, 120))),
                    );
                    ui.label(RichText::new(season).weak());
                    if let Some(sky) = sky {
                        ui.separator();
                        ui.label(sky)
                            .on_hover_text("Weather over the selected yard");
                    }
                    ui.separator();
                    operation::wallet_line(ui, &self.app);
                });
            });
    }

    /// The About dialog: what the island is made of and who surveyed it.
    ///
    /// Raised from the help window rather than from a key of its own, because
    /// a player looking for "what is this" opens the help first and nothing
    /// here is wanted mid-game. That is sufficient for all four sources — see
    /// [`crate::credits`] for why a splash screen is not required, which is a
    /// settled question and not a matter of taste.
    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = self.about_open;
        layout::window(
            ctx,
            "\u{1f41d} Bee Simulator \u{2014} about & data sources",
            460.0,
        )
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| self.about_body(ui));
        self.about_open = open;
    }

    /// The body of the About dialog, split out so a test can draw it without
    /// a window around it.
    fn about_body(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("The island is Tasmania, and it is surveyed rather than invented.")
                .strong()
                .color(colors::readable(ui, Color32::from_rgb(240, 210, 120))),
        );
        ui.add_space(4.0);
        for source in crate::credits::SOURCES {
            ui.label(
                RichText::new(source.what)
                    .strong()
                    .color(colors::readable(ui, Color32::from_rgb(240, 210, 120))),
            );
            ui.label(source.credit);
            if let Some(url) = source.licence {
                ui.hyperlink(url);
            }
            ui.add_space(4.0);
        }
        ui.separator();
        ui.label(crate::credits::COPERNICUS_DISCLAIMER);
        ui.add_space(4.0);
        ui.label(crate::credits::NO_ENDORSEMENT);
        ui.add_space(4.0);
        ui.label("The full text is in the NOTICE file shipped with the game.");
    }

    /// The help window: the game-wide keys and the ones that only mean
    /// something in the view that is open, raised with F1 or the top bar's `?`.
    ///
    /// This was a permanent 220 px column down the left of the window. Most of
    /// it is read once and never again, and at the 900 px minimum width it was
    /// a quarter of the screen, so it became a window the player asks for.
    fn help_window(&mut self, ctx: &egui::Context) {
        if !self.help_open {
            return;
        }
        let mut open = self.help_open;
        layout::window(ctx, "\u{1f41d} Bee Simulator \u{2014} help", 380.0)
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| self.help_body(ui));
        self.help_open = open;
    }

    /// The body of the help window, split out so a test can draw it without a
    /// window around it.
    fn help_body(&mut self, ui: &mut egui::Ui) {
        let hdr = |ui: &mut egui::Ui, s: &str| {
            ui.label(
                RichText::new(s)
                    .strong()
                    .color(colors::readable(ui, Color32::from_rgb(240, 210, 120))),
            );
        };

        let view = match self.view {
            GuiView::Overworld => "Overworld",
            GuiView::Yard => "Apiary yard",
            GuiView::Comb => "Hive comb",
            GuiView::Bench => "Frame bench",
            GuiView::Split => "Split hive",
            GuiView::Forage => "Forage scene",
            GuiView::Operation => "Operation",
        };
        hdr(ui, "Anywhere");
        ui.label("F1 — this help");
        ui.label("V — switch view");
        ui.label("Space — pause/resume");
        ui.label("1–8 — speed 1×/2×/4×/8×/16×/32×/64×/256×");
        ui.label("O — operation dashboard (all colonies)");
        ui.label("K — the comb key");
        ui.label(format!(
            "L — colony log · {QUICK_SAVE_KEYS} — quick save/load"
        ));
        ui.label("Esc (on the map) / F10 — saves & new game");
        ui.separator();
        hdr(ui, &format!("View: {view}"));
        match self.view {
            GuiView::Overworld => {
                ui.label("Arrows / a·w·e·d·x·z — move cursor");
                ui.label("s / Enter — forage tile · open apiary");
                ui.label("Scroll / + − — zoom · Drag — pan");
                ui.label("Click tile — cursor · again — forage");
                ui.label("Click an apiary — open its yard");
                ui.label("Buy an apiary » right panel");
                ui.label("Esc — the game menu");
            }
            GuiView::Yard => {
                ui.label("Left / Right — select hive");
                ui.label("s / Enter · click — open the hive");
                ui.label("b — frame bench (drag frames between hives)");
                ui.label("Add / upgrade boxes » right panel");
                ui.label("Esc — back to the overworld");
            }
            GuiView::Comb => {
                ui.label("Arrows — move over frames");
                ui.label("Drag a frame — swap it with another");
                ui.label("Extract · cut comb · excluder » right panel");
                ui.label("b — frame bench · Esc — back to the yard");
            }
            GuiView::Bench => {
                ui.label("Drag a frame onto another slot to swap");
                ui.label("Drag a box by its label to restack it");
                ui.label("Works across hives — same depth only");
                ui.label("The selected frame is drawn below");
                ui.label("Left / Right — select hive");
                ui.label("b / Esc — back to the apiary yard");
            }
            GuiView::Split => {
                ui.label("Click a frame · arrows — inspect");
                ui.label("Drag frames between the hive and the nucleus");
                ui.label("Esc — cancel, back to the yard");
            }
            GuiView::Forage => {
                ui.label("Esc / s — back to the overworld");
            }
            GuiView::Operation => {
                ui.label("Up / Down · click — pick a colony");
                ui.label("i / f / p — queue inspection / syrup / pollen for the selected keeper");
                ui.label("Keepers — edit queues, payment mode, results and follow-ups");
                ui.label("J — keepers; comma/period — select keeper; R — repeat last job");
                ui.label("f — feed the colony syrup");
                ui.label("p — give it a pollen patty");
                ui.label("s / Enter — open the hive");
                ui.label("O / Esc — back to the overworld");
            }
        }
        ui.separator();
        hdr(ui, "Drawing");
        ui.checkbox(&mut self.settings.bee_sprites, "Sprite bees at small sizes")
            .on_hover_text(
                "Draws distant and crowded bees from a baked sheet instead of as \
             geometry: three or four times fewer vertices on a busy frame. \
             Turn it off if bees look wrong, or to compare the two drawings.",
            );
        ui.add(
            egui::Slider::new(
                &mut self.settings.exaggeration,
                0.0..=terrain::MAX_EXAGGERATION,
            )
            .text("Relief exaggeration"),
        )
        .on_hover_text(
            "How much the hill shading overstates the island's height. \
             Tasmania is 1,600 m tall and a hex is 170 m across, so at true \
             scale even a cliff is a gentle slope and the map shades almost \
             flat; this is what gives the country its shape. 0 is a flat map. \
             Past about 20 the steep ground saturates and starts losing shape \
             rather than gaining it.",
        );
        ui.horizontal(|ui| {
            ui.label("Ground");
            ui.selectable_value(
                &mut self.settings.ground_style,
                terrain::GroundStyle::Natural,
                "Terrain",
            )
            .on_hover_text("Colour the ground by what it is: pasture, forest, moor, rock, town.");
            ui.selectable_value(
                &mut self.settings.ground_style,
                terrain::GroundStyle::Hypsometric,
                "Height",
            )
            .on_hover_text(
                "Colour the ground by how high it is, the way an atlas does. \
                 Hill shading only shows slope, so a high flat plateau and a \
                 low flat plain shade alike — this is what tells them apart. \
                 The sea keeps its own colour.",
            );
        });
        ui.separator();
        // The one route a player has to the landscape data's credits. See
        // `crate::credits` for why a dialog they can open is enough.
        if ui.button("About & data sources").clicked() {
            self.about_open = true;
        }
    }

    /// The colony status dashboard (right panel): whole-operation totals, the
    /// selected apiary, and a full readout for the selected hive — population
    /// and foragers out, queen state, brood, stores and nest temperature — so
    /// the player can read the colony's health at a glance.
    fn status_panel(&mut self, ui: &mut egui::Ui) {
        use crate::sim::{APIARY_COST, MIN_APIARY_DIST, interior::MAX_BOXES};

        // Buttons here only stage intent; the window flags and one-shot actions
        // are applied after the read-only borrow of `self.app` below is done
        // with.
        let mut open_shop = false;
        let mut open_split = false;
        let mut open_bench = false;
        let mut action: Option<PanelAction> = None;
        let split_ready = self.app.split_precheck();
        let cur_view = self.view;
        let show_supplies = self.view == GuiView::Yard;
        let can_buy_apiary = self.app.can_place_apiary_here();
        let a = &self.app;
        let hdr = |ui: &mut egui::Ui, s: &str| {
            ui.label(
                RichText::new(s)
                    .strong()
                    .color(colors::readable(ui, Color32::from_rgb(240, 210, 120))),
            );
        };
        // A "label: value" row with the value emphasised.
        let kv = |ui: &mut egui::Ui, k: &str, v: String| {
            ui.horizontal_wrapped(|ui| {
                ui.label(k);
                ui.label(RichText::new(v).strong());
            });
        };

        // --- Whole operation ------------------------------------------------
        let hives = a.hive_count();
        let bees: usize = a
            .apiaries
            .iter()
            .flat_map(|ap| ap.hives.iter())
            .map(|h| h.population())
            .sum();
        let comb_honey: u64 = a
            .apiaries
            .iter()
            .flat_map(|ap| ap.hives.iter())
            .map(|h| h.counts.honey as u64)
            .sum();
        let bulk: u64 = a.apiaries.iter().map(|ap| ap.stores.honey as u64).sum();
        let packed: u64 = a
            .apiaries
            .iter()
            .map(|ap| ap.stores.packed_jars as u64)
            .sum();

        // The dashboard deliberately withholds what is really in the hives, so
        // while it is up this panel keeps to the books and leaves the truth out.
        let on_dashboard = cur_view == GuiView::Operation;
        hdr(ui, "Colony");
        kv(ui, "Apiaries", format!("{}", a.apiaries.len()));
        kv(ui, "Hives", format!("{hives}"));
        if !on_dashboard {
            kv(ui, "Colony", units::bees(bees as f32));
            kv(ui, "Comb honey", units::honey_mass(comb_honey as f32));
        }
        kv(ui, "Bulk honey", units::honey_mass(bulk as f32));
        kv(ui, "Packed jars", format!("{packed}"));
        operation::economy(ui, a);
        ui.label(
            RichText::new(format!(
                "Market  comb ${:.1} · bulk ${:.1} · jar ${:.1}",
                a.market.comb,
                a.market.bulk,
                a.jar_sale_price()
            ))
            .weak(),
        );
        if ui.button("💰 Shop — buy & sell").clicked() {
            open_shop = true;
        }
        if ui
            .button("📅 Flow calendar")
            .on_hover_text("When each region's flowers yield nectar, month by month")
            .clicked()
        {
            action = Some(PanelAction::OpenCalendar);
        }
        let can_move = if a.vehicles.is_empty() {
            Err("Buy a ute or truck in the shop to move hives")
        } else if a.apiaries.len() < 2 {
            Err("You need a second apiary to move hives to")
        } else {
            Ok(())
        };
        let move_btn = ui
            .add_enabled(can_move.is_ok(), egui::Button::new("🚚 Move hives…"))
            .on_hover_text("Book hives onto a vehicle to move to another apiary overnight");
        let move_btn = match can_move {
            Err(why) => move_btn.on_disabled_hover_text(why),
            Ok(()) => move_btn,
        };
        if move_btn.clicked() {
            action = Some(PanelAction::OpenMoves);
        }
        if ui
            .button("🐝 Wild colonies…")
            .on_hover_text(
                "Swarms, wild colonies and bait hives: catch them, cut them out, explore",
            )
            .clicked()
        {
            action = Some(PanelAction::OpenWild);
        }
        if !on_dashboard
            && ui
                .button("📋 Operation dashboard")
                .on_hover_text("Every colony at a glance, by what you last saw in it (O)")
                .clicked()
        {
            action = Some(PanelAction::OpenOperation);
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("📜 Colony log")
                .on_hover_text("The hive's running history of shortages, swarms and edits (L)")
                .clicked()
            {
                action = Some(PanelAction::OpenLog);
            }
            if ui
                .button("🔑 Comb key")
                .on_hover_text("What every colour on a frame means (k)")
                .clicked()
            {
                action = Some(PanelAction::OpenLegend);
            }
            if ui
                .button("💾 Save")
                .on_hover_text(QUICK_SAVE_HINT)
                .clicked()
            {
                action = Some(PanelAction::Save);
            }
            if ui
                .button("📂 Load")
                .on_hover_text(QUICK_LOAD_HINT)
                .clicked()
            {
                action = Some(PanelAction::Load);
            }
        });
        if ui
            .button("🗂 Saves & new game…")
            .on_hover_text("Save slots, load a saved game, or start a new one (Esc / F10)")
            .clicked()
        {
            action = Some(PanelAction::OpenMenu);
        }
        // Expanding the operation: drop a fresh apiary on the cursor tile. Shown
        // on the overworld, where the cursor picks the site (the sim validates
        // dry, empty ground clear of other yards; see `App::buy_apiary`).
        if cur_view == GuiView::Overworld {
            let afford = a.wallet >= APIARY_COST;
            let buy = ui.add_enabled(
                can_buy_apiary && afford,
                egui::Button::new(format!("🏡 Buy stocked apiary (${APIARY_COST})")),
            ).on_hover_text(format!(
                "Site ${} + nursery-fed nucleus ${} + pine kit ${}. Colony food is syrup/pollen, not saleable honey. No extractor or spare equipment included.",
                crate::sim::APIARY_SITE_COST, crate::sim::NUC_COST, crate::sim::KIT_COST[0]
            ));
            if buy.clicked() {
                action = Some(PanelAction::BuyApiary);
            }
            ui.label(
                RichText::new(format!(
                    "Includes ${} site + ${} nursery-fed nucleus + ${} pine kit.",
                    crate::sim::APIARY_SITE_COST,
                    crate::sim::NUC_COST,
                    crate::sim::KIT_COST[0]
                ))
                .weak(),
            );
            let hint = if !can_buy_apiary {
                format!(
                    "Move the cursor onto empty dry ground ≥{MIN_APIARY_DIST} tiles from other yards"
                )
            } else if !afford {
                format!("Need ${APIARY_COST} to buy an apiary")
            } else {
                format!("Site: tile ({}, {})", a.cursor.0, a.cursor.1)
            };
            ui.label(RichText::new(hint).weak());
        }
        ui.separator();
        if on_dashboard {
            self.apply_panel(open_shop, false, false, action);
            return;
        }

        // --- Selected apiary ------------------------------------------------
        if let Some(ap) = a.apiaries.get(a.sel_apiary) {
            let yard_pop: usize = ap.hives.iter().map(|h| h.population()).sum();
            hdr(ui, &format!("Apiary · {}", ap.region().name()));
            kv(ui, "At tile", format!("({}, {})", ap.pos.0, ap.pos.1));
            let temp = ap.weather.temperature(&a.clock);
            kv(
                ui,
                "Weather",
                format!("{} · {}", ap.weather.sky.name(), units::fmt_temp_c(temp)),
            );
            kv(
                ui,
                "Hives",
                format!("{} · {}", ap.hives.len(), units::bees(yard_pop as f32)),
            );
            kv(
                ui,
                "Jars",
                format!(
                    "{} empty · {} packed",
                    ap.stores.jars, ap.stores.packed_jars
                ),
            );
            // Woodenware and consumables on hand, shown while standing in the
            // yard so the player can see what a split or expansion has to work
            // with without opening the shop.
            if show_supplies {
                let s = &ap.stores;
                hdr(ui, "Supplies");
                kv(ui, "Bulk honey", units::honey_mass(s.honey as f32));
                if let Some(line) = varieties_line(s) {
                    ui.label(RichText::new(line).weak());
                }
                let tiers =
                    |arr: &[u16]| format!("{} pine · {} cedar · {} poly", arr[0], arr[1], arr[2]);
                kv(ui, "Boxes", tiers(&s.boxes));
                kv(ui, "Half boxes", tiers(&s.half_boxes));
                kv(ui, "Lids", tiers(&s.lids));
                kv(ui, "Floors", tiers(&s.floors));
                kv(
                    ui,
                    "Extractor",
                    if s.extractor {
                        "yes".into()
                    } else {
                        "no".into()
                    },
                );
            }
            ui.separator();
        }

        // --- Selected hive --------------------------------------------------
        let Some(hive) = a.current_apiary().hives.get(a.sel_hive) else {
            ui.label("No hive in this yard. Buy a nucleus or move a colony here.");
            let storage = ui.button("Stored frames / frame bench").clicked();
            self.apply_panel(open_shop, storage, false, action);
            return;
        };
        let c = &hive.counts;
        hdr(
            ui,
            &format!("Hive {}/{}", a.sel_hive + 1, a.current_apiary().hives.len()),
        );

        let pop = hive.population();
        let out = hive.bees_foraging();
        let out_frac = if pop > 0 {
            out as f32 / pop as f32
        } else {
            0.0
        };
        kv(
            ui,
            "Population",
            format!(
                "{} · {}",
                units::bees(pop as f32),
                units::frames_of_bees(pop as f32)
            ),
        );
        ui.add(
            egui::ProgressBar::new(out_frac)
                .desired_width(ui.available_width().min(228.0))
                .text(format!(
                    "{} foraging ({:.0}%)",
                    units::bees(out as f32),
                    out_frac * 100.0
                )),
        );

        // Queen state.
        if hive.is_queenless() {
            let msg = match hive.queenless_remaining(a.clock.tick) {
                Some(t) => format!(
                    "Queenless · requeens in {:.1}d",
                    t as f32 / TICKS_PER_DAY as f32
                ),
                None => "Queenless".to_string(),
            };
            ui.label(
                RichText::new(msg)
                    .strong()
                    .color(colors::readable(ui, Color32::from_rgb(240, 130, 110))),
            );
        } else {
            ui.label(
                RichText::new(format!("Queen laying (frame {})", hive.queen_frame + 1))
                    .color(colors::readable(ui, Color32::from_rgb(240, 140, 200))),
            );
        }
        ui.label(RichText::new(queen_label(&hive.queen, a.clock.tick)).weak());
        ui.label(RichText::new(drone_pool_label(&hive.drones)).weak())
            .on_hover_text(
                "A queen reared here mates with the drones within about 8 km. \
                 Her daughters take half their traits from them, so a yard full \
                 of one line keeps that line; wild and unknown drones pull it \
                 toward feral stock: hardy, but hot.",
            );
        ui.horizontal_wrapped(|ui| {
            ui.label("Requeen:");
            for grade in crate::sim::QueenGrade::ALL {
                if ui
                    .add_enabled(
                        a.wallet >= grade.cost(),
                        egui::Button::new(format!("👑 {} ${}", grade.name(), grade.cost())),
                    )
                    .on_hover_text(queen_grade_blurb(grade))
                    .clicked()
                {
                    action = Some(PanelAction::BuyQueen(grade));
                }
            }
        });

        let brood_cells = (c.eggs + c.larvae + c.capped) as f32;
        kv(
            ui,
            "Brood",
            format!(
                "{} of brood · {} cells",
                units::frames_of_brood(brood_cells),
                units::brood_cells(brood_cells)
            ),
        );
        kv(
            ui,
            "  of which",
            format!(
                "{} egg · {} larva · {} capped",
                units::brood_cells(c.eggs as f32),
                units::brood_cells(c.larvae as f32),
                units::brood_cells(c.capped as f32)
            ),
        );
        kv(ui, "Honey", units::honey_mass(c.honey as f32));
        kv(ui, "Nectar", units::honey_mass(c.nectar as f32));
        kv(
            ui,
            "Pollen",
            format!(
                "{} · {} cured",
                units::pollen_mass(c.pollen as f32),
                units::pollen_mass(c.bread as f32)
            ),
        );
        if c.syrup > 0 {
            kv(ui, "Syrup", units::honey_mass(c.syrup as f32));
        }
        kv(ui, "Water carriers", units::bees(hive.water as f32));
        if ui
            .add_enabled(
                a.wallet >= crate::sim::FEED_COST,
                egui::Button::new(format!("🥣 Feed syrup (${})", crate::sim::FEED_COST)),
            )
            .on_hover_text(format!(
                "Pour in {} of sugar syrup — buys a short colony the days it needs",
                units::honey_mass(crate::sim::FEED_PACK as f32)
            ))
            .clicked()
        {
            action = Some(PanelAction::Feed);
        }
        if ui
            .add_enabled(
                a.wallet >= crate::sim::PATTY_COST,
                egui::Button::new(format!("🌼 Pollen patty (${})", crate::sim::PATTY_COST)),
            )
            .on_hover_text(format!(
                "Lay {} of pollen substitute by the brood — protein syrup can't give",
                units::pollen_mass(crate::sim::PATTY_PACK as f32)
            ))
            .clicked()
        {
            action = Some(PanelAction::Patty);
        }

        // Comb build-out: how much of the drawn comb is in use.
        let drawn = c.drawn();
        let used = c.used();
        let comb_frac = if drawn > 0 {
            used as f32 / drawn as f32
        } else {
            0.0
        };
        ui.add(
            egui::ProgressBar::new(comb_frac)
                .desired_width(ui.available_width().min(228.0))
                .text(format!(
                    "{}/{} cells used · {} box",
                    units::real_cells(used as f32),
                    units::real_cells(drawn as f32),
                    hive.boxes()
                )),
        );

        // Nest temperature, flagged when it drifts out of the brood's safe band.
        let nest = if hive.nest_overheating() {
            RichText::new(format!(
                "Nest {} · overheating",
                units::fmt_temp_c(hive.hive_temp)
            ))
            .strong()
            .color(colors::readable(ui, Color32::from_rgb(255, 120, 90)))
        } else if hive.nest_chilled() {
            RichText::new(format!(
                "Nest {} · chilled",
                units::fmt_temp_c(hive.hive_temp)
            ))
            .strong()
            .color(colors::readable(ui, Color32::from_rgb(120, 180, 255)))
        } else {
            RichText::new(format!(
                "Nest {} · steady",
                units::fmt_temp_c(hive.hive_temp)
            ))
            .weak()
        };
        ui.label(nest);

        // --- Manage this hive ----------------------------------------------
        // Woodenware and harvest actions, reusing the exact economy the TUI
        // drives (boxes come from — and return to — the apiary's stores, bought
        // at the shop). Shown when a specific hive is in focus.
        if matches!(cur_view, GuiView::Comb | GuiView::Yard) {
            ui.separator();
            hdr(ui, "Manage hive");
            let n_boxes = hive.boxes();
            let mat = a.build_material();
            let have_deep = a.current_apiary().stores.boxes.iter().any(|&n| n > 0);
            let have_half = a.current_apiary().stores.half_boxes.iter().any(|&n| n > 0);
            let room = n_boxes < MAX_BOXES;
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Height {n_boxes}/{MAX_BOXES}"));
                if ui
                    .button(format!("Wood: {}", mat.name()))
                    .on_hover_text("Cycle the material the next box is built from")
                    .clicked()
                {
                    action = Some(PanelAction::CycleTier);
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(room, egui::Button::new("➕ Box"))
                    .on_hover_text(
                        "Plan a full-depth super; review stock and payment before queueing",
                    )
                    .clicked()
                {
                    action = Some(PanelAction::AddBox);
                }
                if ui
                    .add_enabled(room, egui::Button::new("➕ Half"))
                    .on_hover_text("Plan a shallow super; review stock and payment before queueing")
                    .clicked()
                {
                    action = Some(PanelAction::AddHalfBox);
                }
                if ui
                    .add_enabled(n_boxes > 1, egui::Button::new("➖ Top box"))
                    .on_hover_text("Reclaim the empty top box into stores")
                    .clicked()
                {
                    action = Some(PanelAction::RemoveBox);
                }
            });
            if room && !have_deep && !have_half {
                ui.label(RichText::new("No spare boxes — buy some at the shop").weak());
            }
            if ui
                .button("⬆ Upgrade woodenware")
                .on_hover_text("Swap in the warmest lids, floors and boxes you have in stores")
                .clicked()
            {
                action = Some(PanelAction::Upgrade);
            }
            if ui
                .button("⚙ Colony settings")
                .on_hover_text("Tune this hive's per-season foraging, brood and comb targets")
                .clicked()
            {
                action = Some(PanelAction::OpenSettings);
            }

            // Harvesting the honey off a single frame — only meaningful when
            // one frame is on screen (the comb view).
            if cur_view == GuiView::Comb {
                let sel = hive.selected_frame;

                // The queen excluder: a grate above a box that pens the queen
                // into the brood nest below it. `toggle_excluder` acts on the
                // box holding the selected frame (clamped so it can never cap
                // the topmost box), so spell out where it will land.
                let sel_box = sel / FRAMES_PER_BOX;
                let target = sel_box.min(n_boxes.saturating_sub(2));
                let fitted = hive.queen_excluder;
                let excl_label = match fitted {
                    Some(p) if p == target => format!("⊟ Lift the excluder off box {}", p + 1),
                    _ => format!("⊞ Fit an excluder above box {}", target + 1),
                };
                ui.separator();
                if ui
                    .add_enabled(n_boxes >= 2, egui::Button::new(excl_label))
                    .on_hover_text(
                        "Confine the queen to the boxes at or below the excluder so the supers \
                         above it stay free of brood",
                    )
                    .clicked()
                {
                    action = Some(PanelAction::ToggleExcluder);
                }
                let excl_note = match fitted {
                    _ if n_boxes < 2 => "Needs a second box to fit an excluder".to_string(),
                    Some(p) => format!("Excluder fitted above box {}", p + 1),
                    None => "No excluder — the queen may lay anywhere".to_string(),
                };
                ui.label(RichText::new(excl_note).weak());

                let capped = hive.frame_honey(sel);
                let nectar = hive.frame_nectar(sel);
                let has_extractor = a.current_apiary().stores.extractor;
                ui.separator();
                kv(
                    ui,
                    &format!("Frame {}", sel + 1),
                    format!(
                        "{} capped · {} nectar",
                        units::honey_mass(capped as f32),
                        units::honey_mass(nectar as f32)
                    ),
                );
                if capped + nectar > 0 {
                    let mix = &hive.frames[sel].honey_mix;
                    let kind = hive.frame_variety(sel);
                    let text = match kind {
                        crate::sim::Honey::Blend => format!(
                            "Wildflower blend · no flower reaches {:.0}%",
                            kind.purity() * 100.0
                        ),
                        k => format!(
                            "{} {:.0}% · sells ×{:.1}",
                            k.name(),
                            k.share(mix) * 100.0,
                            k.price_mul()
                        ),
                    };
                    ui.label(RichText::new(text).weak()).on_hover_text(format!(
                        "{}\nA frame sells under one flower's name when at least {:.0}% \
                         of its honey came from it",
                        crate::sim::honey::breakdown(mix),
                        kind.purity() * 100.0
                    ));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(capped > 0, egui::Button::new("🍯 Queue harvest"))
                        .on_hover_text(
                            "Spin this frame's honey into the bulk store, keeping the comb",
                        )
                        .clicked()
                    {
                        action = Some(PanelAction::Extract);
                    }
                    if ui
                        .add_enabled(capped > 0, egui::Button::new("🔪 Cut comb"))
                        .on_hover_text("Sell this frame as cut comb — the drawn comb goes with it")
                        .clicked()
                    {
                        action = Some(PanelAction::SellComb);
                    }
                });
                if !has_extractor {
                    ui.label(RichText::new("Buy an extractor at the shop to spin frames").weak());
                }

                // Frame relocation: pick up the selected frame, then select
                // another and drop it to swap the two (reusing the TUI's
                // `toggle_frame_swap`; only same-depth frames may swap).
                let held = a.frame_swap;
                let label = match held {
                    Some(src) if src == sel => "Put the frame back".to_string(),
                    Some(src) => format!("Drop frame {} here (swap)", src + 1),
                    None => format!("Move frame {}", sel + 1),
                };
                if ui
                    .button(label)
                    .on_hover_text(
                        "Pick up this frame, then select another slot and drop it to swap the two \
                         (same depth only). You can also drag a frame straight onto another slot.",
                    )
                    .clicked()
                {
                    action = Some(PanelAction::SwapFrame);
                }
                if let Some(src) = held {
                    ui.label(
                        RichText::new(format!("Holding frame {} — pick a slot to swap", src + 1))
                            .weak()
                            .color(colors::readable(ui, Color32::from_rgb(220, 190, 120))),
                    );
                }
            }
        }

        // Splitting spins the selected hive off into a new nucleus. Gate it on
        // the same preconditions the sim checks and explain when it's not ready.
        ui.separator();
        // The frame bench stands every hive in the yard side by side so frames
        // can be dragged between them — the yard job that needs two hives open
        // at once.
        if ui
            .button("🧰 Frame bench")
            .on_hover_text("Drag frames between this yard's hives and protected storage (b)")
            .clicked()
        {
            open_bench = true;
        }
        let split_btn =
            ui.add_enabled(split_ready.is_ok(), egui::Button::new("🐝 Split this hive"));
        if split_btn.clicked() {
            open_split = true;
        }
        if let Err(reason) = split_ready {
            ui.label(
                RichText::new(reason)
                    .weak()
                    .color(colors::readable(ui, Color32::from_rgb(200, 160, 120))),
            );
        }

        self.apply_panel(open_shop, open_bench, open_split, action);
    }

    /// Release the status panel's read borrow by flipping the window flags and
    /// applying any staged one-shot action last (each reuses the TUI's own
    /// economy method, so the GUI and TUI behave identically and share the same
    /// toasts/guards).
    fn apply_panel(
        &mut self,
        open_shop: bool,
        open_bench: bool,
        open_split: bool,
        action: Option<PanelAction>,
    ) {
        if open_shop {
            self.shop_open = true;
        }
        if open_bench {
            self.view = GuiView::Bench;
        }
        if open_split {
            self.split_slots = [None; FRAMES_PER_BOX];
            self.split_buy_queen = false;
            // The split view draws the parent's comb and runs as an interior
            // view, so it is a way into the hive like any other.
            self.enter_hive(self.app.sel_apiary, self.app.sel_hive, GuiView::Split);
        }
        if let Some(act) = action {
            match act {
                PanelAction::Extract => {
                    self.plan_harvest(vec![self.app.current_hive().selected_frame])
                }
                PanelAction::SellComb => self.app.sell_comb(),
                PanelAction::AddBox => self.queue_selected(crate::app::keepers::Work::AddBox {
                    deep: true,
                    tier: self.app.build_material().tier(),
                }),
                PanelAction::AddHalfBox => self.queue_selected(crate::app::keepers::Work::AddBox {
                    deep: false,
                    tier: self.app.build_material().tier(),
                }),
                PanelAction::RemoveBox => self.queue_selected(crate::app::keepers::Work::RemoveBox),
                PanelAction::CycleTier => self.app.cycle_build_tier(),
                PanelAction::Upgrade => self.queue_selected(crate::app::keepers::Work::Upgrade),
                PanelAction::SwapFrame => {
                    let frame = self.app.current_hive().selected_frame;
                    if let Some(from) = self.app.frame_swap.take() {
                        match self.app.work_target(self.app.sel_apiary, self.app.sel_hive) {
                            Ok(other) => {
                                self.queue_selected(crate::app::keepers::Work::SwapFrame {
                                    from,
                                    other,
                                    to: frame,
                                })
                            }
                            Err(why) => self.app.set_toast(why),
                        }
                    } else {
                        self.app.frame_swap = Some(frame);
                    }
                }
                PanelAction::OpenSettings => self.settings_open = true,
                PanelAction::OpenLog => self.log_open = true,
                PanelAction::OpenLegend => self.legend_open = true,
                PanelAction::OpenCalendar => self.calendar_open = true,
                PanelAction::OpenMoves => self.moves_open = true,
                PanelAction::OpenWild => self.wild_open = true,
                PanelAction::ToggleExcluder => {
                    self.queue_selected(crate::app::keepers::Work::Excluder {
                        frame: self.app.current_hive().selected_frame,
                    })
                }
                PanelAction::BuyApiary => self.app.buy_apiary(),
                PanelAction::Save => self.app.save_game(),
                PanelAction::Load => self.load_game(),
                PanelAction::OpenMenu => self.menu.open(),
                PanelAction::OpenOperation => {
                    let n = self.app.colonies().len();
                    self.app.op_sel = self.app.op_sel.min(n.saturating_sub(1));
                    self.view = GuiView::Operation;
                }
                PanelAction::Feed => {
                    self.queue_selected(crate::app::keepers::Work::Feed);
                }
                PanelAction::Patty => {
                    self.queue_selected(crate::app::keepers::Work::Patty);
                }
                PanelAction::BuyQueen(grade) => {
                    self.queue_selected(crate::app::keepers::Work::Requeen(grade))
                }
            }
        }
    }

    /// The market / supplies window: buy woodenware, jars and an extractor into
    /// the selected apiary, and sell or pack its honey. Driven by the same
    /// [`App::shop_rows`] / [`App::shop_do`] the TUI overlay uses, so the two
    /// stay in lock-step.
    fn shop_window(&mut self, ctx: &egui::Context) {
        if !self.shop_open {
            return;
        }
        use crate::sim::{
            BOX_COST, EXTRACTOR_COST, FLOOR_COST, HALF_BOX_COST, HONEY_PER_JAR, JAR_PACK,
            JAR_PACK_COST, KIT_COST, LID_COST, Material, NUC_COST, NUC_FRAMES,
        };
        let mut open = self.shop_open;
        let mut rows = self.app.shop_rows();
        if self.app.current_apiary().stores.extractor {
            rows.insert(2, ShopRow::BuyExtractor);
        }
        let wallet = self.app.wallet;
        let (mc, mb, mj) = (
            self.app.market.comb,
            self.app.market.bulk,
            self.app.jar_sale_price(),
        );
        let stores = self.app.current_apiary().stores.clone();
        let bulk_value = self.app.bulk_value(&stores);
        let region = self.app.current_apiary().region().name().to_string();
        let nuc_ready = self.app.nuc_precheck();
        let vehicles = self.app.vehicles.clone();
        let mut action: Option<ShopRow> = None;
        let mut qty = self.shop_qty;

        layout::long_window(ctx, "💰 Market & supplies", 540.0)
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(format!("Apiary · {region}")).strong())
                        .truncate(),
                )
                .on_hover_text(&region);
                ui.label(
                    RichText::new(format!("Wallet ${wallet}"))
                        .strong()
                        .color(colors::readable(ui, Color32::from_rgb(120, 210, 120))),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Market  comb ${mc:.2} · bulk ${mb:.2} · jar ${mj:.2}"
                        ))
                        .color(colors::readable(ui, Color32::from_rgb(220, 200, 120))),
                    )
                    .truncate(),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Bulk honey {} · empty jars {} · packed {}{}",
                            units::honey_mass(stores.honey as f32),
                            stores.jars,
                            stores.packed_jars,
                            if stores.extractor {
                                " · ✔ extractor"
                            } else {
                                ""
                            }
                        ))
                        .weak(),
                    )
                    .truncate(),
                );
                let varieties = varieties_line(&stores).unwrap_or_default();
                ui.add(egui::Label::new(RichText::new(&varieties).weak()).truncate())
                    .on_hover_text(varieties);
                ui.separator();

                // How many a buy button takes at once. Stocking up an apiary
                // means buying the same box eight times over, which is a lot of
                // clicking for something the shop can just as well do in one.
                ui.horizontal(|ui| {
                    ui.label("Buy");
                    for q in ShopQty::ALL {
                        ui.selectable_value(&mut qty, q, q.label());
                    }
                    ui.label(RichText::new("at a time").weak());
                });
                ui.separator();

                // The two text columns are pinned to fixed widths: otherwise a
                // row whose detail line changes length (the nucleus row's
                // reason text shortens the moment a hive kit is in stores)
                // would resize the column and slide every buy button sideways
                // out from under the pointer.
                let wide = ui.available_width() >= 440.0;
                let detail_w = if wide { 190.0 } else { 0.0 };
                let name_w = (ui.available_width() - detail_w - 116.0).max(80.0);
                fn fixed_label(ui: &mut egui::Ui, w: f32, text: RichText) {
                    ui.add_sized(vec2(w, 20.0), egui::Label::new(text.clone()).truncate())
                        .on_hover_text(text);
                }

                egui::Grid::new("shop_grid")
                    .num_columns(if wide { 3 } else { 2 })
                    .spacing([10.0, 6.0])
                    .striped(true)
                    .show(ui, |ui| {
                        let mut section = None;
                        for row in &rows {
                            // A heading whenever the list moves on to another
                            // kind of thing, so the woodenware doesn't read as
                            // one long undifferentiated list.
                            let this_section = shop_section(*row);
                            if section != Some(this_section) {
                                section = Some(this_section);
                                fixed_label(
                                    ui,
                                    name_w,
                                    RichText::new(this_section).strong().color(colors::readable(
                                        ui,
                                        Color32::from_rgb(240, 210, 120),
                                    )),
                                );
                                if wide {
                                    fixed_label(ui, detail_w, RichText::new(""));
                                }
                                ui.label("");
                                ui.end_row();
                            }
                            // Per row: display name, a right-hand detail, the
                            // button label, whether it's a sell action, and
                            // whether it can be done right now.
                            let (name, detail, btn, sell, enabled): (
                                String,
                                String,
                                String,
                                bool,
                                bool,
                            ) = match *row {
                                ShopRow::SellBulk => {
                                    let n = stores.honey;
                                    let value = bulk_value;
                                    (
                                        "Sell bulk honey".into(),
                                        format!("{} » ${value}", units::honey_mass(n as f32)),
                                        "Sell".into(),
                                        true,
                                        n > 0,
                                    )
                                }
                                ShopRow::PackJars => {
                                    let can = App::packable(&stores);
                                    (
                                        "Pack jars".into(),
                                        format!(
                                            "fill {can} ({}/jar)",
                                            units::honey_mass(HONEY_PER_JAR as f32)
                                        ),
                                        "Pack".into(),
                                        true,
                                        true,
                                    )
                                }
                                ShopRow::BuyExtractor => (
                                    "Honey extractor".into(),
                                    "keeps comb on extract".into(),
                                    if stores.extractor {
                                        "Owned".into()
                                    } else {
                                        format!("${EXTRACTOR_COST}")
                                    },
                                    false,
                                    !stores.extractor && wallet >= EXTRACTOR_COST,
                                ),
                                ShopRow::BuyJars => (
                                    format!("Empty jars ×{JAR_PACK}"),
                                    format!("have {}", stores.jars),
                                    format!("${JAR_PACK_COST}"),
                                    false,
                                    wallet >= JAR_PACK_COST,
                                ),
                                ShopRow::Nuc => (
                                    "Nucleus colony".into(),
                                    match &nuc_ready {
                                        Ok(()) => {
                                            format!(
                                                "{NUC_FRAMES} frames, queen + nursery syrup/pollen"
                                            )
                                        }
                                        Err(why) => why.to_string(),
                                    },
                                    format!("${NUC_COST}"),
                                    false,
                                    nuc_ready.is_ok(),
                                ),
                                ShopRow::Kit(t) => (
                                    format!("{} hive kit", Material::from_tier(t).name()),
                                    format!(
                                        "box + lid + floor · save ${}",
                                        BOX_COST[t] + LID_COST[t] + FLOOR_COST[t] - KIT_COST[t]
                                    ),
                                    format!("${}", KIT_COST[t]),
                                    false,
                                    wallet >= KIT_COST[t],
                                ),
                                ShopRow::Box(t) => (
                                    format!("{} box", Material::from_tier(t).name()),
                                    format!("have {}", stores.boxes[t]),
                                    format!("${}", BOX_COST[t]),
                                    false,
                                    wallet >= BOX_COST[t],
                                ),
                                ShopRow::HalfBox(t) => (
                                    format!("{} half box", Material::from_tier(t).name()),
                                    format!("have {}", stores.half_boxes[t]),
                                    format!("${}", HALF_BOX_COST[t]),
                                    false,
                                    wallet >= HALF_BOX_COST[t],
                                ),
                                ShopRow::Lid(t) => (
                                    format!("{} lid", Material::from_tier(t).name()),
                                    format!("have {}", stores.lids[t]),
                                    format!("${}", LID_COST[t]),
                                    false,
                                    wallet >= LID_COST[t],
                                ),
                                ShopRow::Floor(t) => (
                                    format!("{} floor", Material::from_tier(t).name()),
                                    format!("have {}", stores.floors[t]),
                                    format!("${}", FLOOR_COST[t]),
                                    false,
                                    wallet >= FLOOR_COST[t],
                                ),
                                ShopRow::Vehicle(v) => (
                                    v.name().into(),
                                    format!(
                                        "{} hives a trip · have {}",
                                        v.capacity(),
                                        vehicles.iter().filter(|&&o| o == v).count()
                                    ),
                                    format!("${}", v.cost()),
                                    false,
                                    wallet >= v.cost(),
                                ),
                            };
                            let name_col = if sell {
                                Color32::from_rgb(150, 210, 150)
                            } else {
                                Color32::from_rgb(220, 220, 225)
                            };
                            // The chosen quantity, trimmed to what the wallet
                            // can actually stand, so the button never promises
                            // more than it can deliver.
                            let n = qty.count(row.unit_cost(), wallet).max(1);
                            let stacked = row.stackable() && n > 1;
                            let btn_label = match row.unit_cost() {
                                Some(c) if stacked => format!("{n}× ${}", c * n as u64),
                                _ => btn,
                            };
                            fixed_label(
                                ui,
                                name_w,
                                RichText::new(name).color(colors::readable(ui, name_col)),
                            );
                            if wide {
                                fixed_label(ui, detail_w, RichText::new(&detail).weak());
                            }
                            if ui
                                .add_enabled_ui(enabled, |ui| {
                                    ui.add_sized(
                                        vec2(96.0, 20.0),
                                        egui::Button::new(&btn_label).truncate(),
                                    )
                                })
                                .inner
                                .on_hover_text(format!("{btn_label}\n{detail}"))
                                .on_disabled_hover_text(&detail)
                                .clicked()
                            {
                                action = Some(*row);
                            }
                            ui.end_row();
                        }
                    });
            });

        self.shop_qty = qty;
        if let Some(row) = action {
            let n = qty.count(row.unit_cost(), wallet).max(1);
            if matches!(row, ShopRow::PackJars) {
                self.queue_selected(crate::app::keepers::Work::Pack);
            } else {
                self.app.shop_do_n(row, n);
            }
        }
        self.shop_open = open;
    }

    /// The colony-settings window: tune this hive's behaviour for each season
    /// with sliders. Reads a copy of the season's [`HiveSettings`], builds the
    /// sliders on that copy, then writes any change back through the App —
    /// plain fields directly, and the three outdoor roles through
    /// [`App::set_role_frac_to`] so the sim's "roles sum to <= 1, rest are house
    /// bees" rule stays the single source of truth (shared with the TUI).
    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        if self.app.current_apiary().hives.is_empty() {
            layout::window(ctx, "⚙ Colony settings", 340.0)
                .open(&mut self.settings_open)
                .show(ctx, |ui| {
                    ui.label("No hive selected in this yard.");
                });
            return;
        }
        use crate::app::SettingField;
        use crate::sim::Season;

        let mut open = self.settings_open;
        let edit_season = self.app.edit_season;
        let live_season = self.app.clock.season();
        let (rmin, rmax) = self.app.scout_range_bounds();
        let hive_no = self.app.sel_hive + 1;
        // A copy of the edited season's settings to drive the sliders; changes
        // are collected and applied to the App after the window closure.
        let mut s = *self.app.current_hive().settings.get(edit_season);
        let house = s.house_frac();

        let seasons = [
            Season::Spring,
            Season::Summer,
            Season::Autumn,
            Season::Winter,
        ];
        let mut new_season: Option<Season> = None;
        let mut role_change: Option<(SettingField, f32)> = None;
        let mut plain_change = false;

        layout::window(ctx, "⚙ Colony settings", 340.0)
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!("Hive {hive_no}"))
                        .strong()
                        .color(colors::readable(ui, Color32::from_rgb(240, 210, 120))),
                );
                ui.label(
                    RichText::new(
                        "Each season is tuned separately; the colony always uses \
                         the current season's settings. Editing another season \
                         pre-sets it for when it arrives.",
                    )
                    .weak(),
                );
                ui.separator();

                // Season picker — highlight the one being edited, mark the live one.
                ui.horizontal_wrapped(|ui| {
                    for sea in seasons {
                        let mut label = sea.name().to_string();
                        if sea == live_season {
                            label.push_str(" (now)");
                        }
                        if ui.selectable_label(sea == edit_season, label).clicked() {
                            new_season = Some(sea);
                        }
                    }
                });
                ui.separator();

                // Plain 0..=1 targets, written straight back to the season.
                if ui
                    .add(egui::Slider::new(&mut s.pollen_ratio, 0.0..=1.0).text("Pollen vs nectar"))
                    .changed()
                {
                    plain_change = true;
                }
                // No egg-rate slider: since S2 the queen's laying rate follows
                // day length, pollen, nurses and stores. A beekeeper cannot
                // order a queen to lay less, so neither can the player.
                if ui
                    .add(
                        egui::Slider::new(&mut s.target_empty, 0.0..=1.0).text("Empty comb target"),
                    )
                    .changed()
                {
                    plain_change = true;
                }
                if ui
                    .add(egui::Slider::new(&mut s.scout_range, rmin..=rmax).text("Scout range"))
                    .changed()
                {
                    plain_change = true;
                }
                ui.separator();

                // The three outdoor roles: independent sliders, but each is
                // capped by the App so the trio never exceeds the whole force.
                ui.label(RichText::new("Worker roles (rest stay in as house bees)").strong());
                if ui
                    .add(egui::Slider::new(&mut s.gatherer_frac, 0.0..=1.0).text("Gatherers"))
                    .changed()
                {
                    role_change = Some((SettingField::Gatherer, s.gatherer_frac));
                }
                if ui
                    .add(egui::Slider::new(&mut s.water_frac, 0.0..=1.0).text("Water crew"))
                    .changed()
                {
                    role_change = Some((SettingField::Water, s.water_frac));
                }
                if ui
                    .add(egui::Slider::new(&mut s.scout_frac, 0.0..=1.0).text("Scouts"))
                    .changed()
                {
                    role_change = Some((SettingField::Scout, s.scout_frac));
                }
                ui.label(
                    RichText::new(format!("House bees {:.0}%", house * 100.0))
                        .weak()
                        .color(colors::readable(ui, Color32::from_rgb(150, 200, 230))),
                );
            });

        // Apply staged changes after the borrow of `self.app` above is done. Each
        // kind of change is applied independently: a slider drag and a season
        // switch can both land in the same frame, and dropping either would
        // silently swallow the player's input.
        if let Some((field, value)) = role_change {
            self.app.set_role_frac_to(field, value);
        }
        if plain_change {
            let dst = self.app.current_hive_mut().settings.get_mut(edit_season);
            dst.pollen_ratio = s.pollen_ratio;
            dst.target_empty = s.target_empty;
            dst.scout_range = s.scout_range;
        }
        // Switch last, so any edit above still lands on the season it was made
        // against rather than the newly selected one.
        if let Some(sea) = new_season {
            self.app.edit_season = sea;
        }
        self.settings_open = open;
    }

    /// The split-a-hive view: the parent hive and the new nucleus box stood side
    /// by side as two side-on stacks, then a comb detail of whichever frame is
    /// being inspected, then the split controls. Frames are dragged out of the
    /// parent and hung in whichever nucleus slot the player likes — honey,
    /// pollen, brood, even the queen's own frame (she stays with the parent) —
    /// rearranged within the nucleus, or dragged back home. Nothing moves in the
    /// sim until the split is confirmed; drives [`App::perform_split_slots`].
    fn draw_split_view(&mut self, ui: &mut egui::Ui) {
        use crate::sim::{Hive, Material, QUEEN_COST, QueenGrade};

        let full = ui.available_rect_before_wrap();
        let compact = full.width() < 700.0;
        let stack_bottom = if compact {
            full.top() + full.height() * 0.45
        } else {
            full.bottom()
        };
        let stack_w = if compact {
            (full.width() - 6.0) * 0.5
        } else {
            (full.width() * 0.17).clamp(110.0, 190.0)
        };
        let ctrl_w = (full.width() * 0.28).clamp(220.0, 290.0);
        let parent_rect =
            egui::Rect::from_min_max(full.min, egui::pos2(full.left() + stack_w, stack_bottom));
        let nuc_rect = egui::Rect::from_min_max(
            egui::pos2(full.left() + stack_w + 6.0, full.top()),
            egui::pos2(full.left() + 2.0 * stack_w + 6.0, stack_bottom),
        );
        let comb_rect = egui::Rect::from_min_max(
            egui::pos2(nuc_rect.right(), full.top()),
            egui::pos2(full.right() - ctrl_w, full.bottom()),
        );
        let ctrl_rect = if compact {
            egui::Rect::from_min_max(egui::pos2(full.left(), stack_bottom + 6.0), full.max)
        } else {
            egui::Rect::from_min_max(egui::pos2(full.right() - ctrl_w, full.top()), full.max)
        };

        // Eligible frames (any drawn deep frame). Send home any frame that has
        // become ineligible under the bees' feet so the confirm can't carry a
        // stale index.
        let eligible = self.app.current_hive().splittable_frames();
        for slot in self.split_slots.iter_mut() {
            if slot.is_some_and(|fi| !eligible.contains(&fi)) {
                *slot = None;
            }
        }
        let slots = self.split_slots;
        let lifted: Vec<usize> = slots.iter().flatten().copied().collect();
        let parent = self.app.sel_hive;

        // The nucleus box as it will be hived: the parent's frames (still really
        // in the parent until the split) hung in their chosen slots, in the
        // cheapest woodenware in stores.
        let nuc = {
            let p = self.app.current_hive();
            let mut nuc = Hive::new_split(p.pos, self.app.clock.tick);
            for (slot, fi) in slots.iter().enumerate() {
                if let Some(fi) = *fi
                    && slot < nuc.frames.len()
                {
                    nuc.frames[slot].cells = p.frames[fi].cells.clone();
                    // Writing `cells` directly goes round `Frame::set_at`, so
                    // the frame's search index and its render stamp are both
                    // out of date until this puts them back. The preview is
                    // drawn from, so it has to hold to the same rule as the
                    // comb proper.
                    nuc.frames[slot].rebuild_bits();
                }
            }
            nuc.queen_frame = usize::MAX;
            nuc.selected_frame = slots
                .iter()
                .position(|s| *s == Some(p.selected_frame))
                .unwrap_or(usize::MAX);
            if let Some((bt, lt, ft)) = self.app.spare_woodenware(self.app.sel_apiary) {
                nuc.set_box_material(0, Material::from_tier(bt));
                nuc.lid = Material::from_tier(lt);
                nuc.floor = Material::from_tier(ft);
            }
            nuc
        };

        // Split rules for a held frame: a parent frame may go into any nucleus
        // slot (the frame already there goes home) if it has drawn comb;
        // nucleus frames swap slots freely or go home when dropped anywhere on
        // the parent; and parent frames still swap among themselves, but not
        // into a slot whose frame is out in the nucleus.
        let rule = |drag: &stack::FrameDrag, slot: crate::app::FrameRef| {
            if drag.from == slot {
                return Some((false, ""));
            }
            match (drag.from.hive == SPLIT_NUC, slot.hive == SPLIT_NUC) {
                (false, true) if !eligible.contains(&drag.from.frame) => {
                    Some((false, "bare foundation — nothing to move"))
                }
                (_, true) | (true, false) => Some((true, "")),
                (false, false) if lifted.contains(&slot.frame) => {
                    Some((false, "that frame is in the nucleus"))
                }
                (false, false) => None,
            }
        };

        let sub = self.sub_tick();
        let time = self.anim_time();
        let parent_opts = stack::StackOpts {
            hive: parent,
            vacant: Some(&lifted),
            verdict: Some(&rule),
            caption: Some(format!("Hive {}", parent + 1)),
            draggable: true,
            time: Some(time),
        };
        let parent_event =
            stack::draw_stack(ui, parent_rect, self.app.current_hive(), &parent_opts);
        let nuc_opts = stack::StackOpts {
            hive: SPLIT_NUC,
            vacant: None,
            verdict: Some(&rule),
            caption: Some("Nucleus".to_string()),
            draggable: true,
            time: Some(time),
        };
        let nuc_event = stack::draw_stack(ui, nuc_rect, &nuc, &nuc_opts);
        if !compact {
            comb::draw_comb(ui, &self.app, sub, comb_rect);
        }

        // A nucleus frame in mid-air isn't one of the apiary's hives, so the
        // shared ghost can't find it: draw it from the preview box here.
        if let Some(drag) = egui::DragAndDrop::payload::<stack::FrameDrag>(ui.ctx())
            && drag.from.hive == SPLIT_NUC
            && let Some(p) = ui.ctx().pointer_interact_pos()
        {
            stack::draw_frame_ghost(ui, &nuc, drag.from.frame, p);
        }

        // Read-only bits for the controls, gathered before the child UI borrows.
        let ready = self.app.split_precheck();
        let wallet = self.app.wallet;
        let hive_no = parent + 1;
        let sel = self.app.current_hive().selected_frame;
        let honey = self.app.current_hive().frame_honey(sel);
        let nectar = self.app.current_hive().frame_nectar(sel);
        let sel_slot = slots.iter().position(|s| *s == Some(sel));
        let brood: usize = nuc.frames.iter().map(|f| f.count(|c| c.is_brood())).sum();
        let mut do_split = false;
        let mut cancel = false;
        let mut send_home = false;

        let builder = egui::UiBuilder::new()
            .max_rect(ctrl_rect)
            .layout(egui::Layout::top_down(egui::Align::Min));
        ui.scope_builder(builder, |ui| {
            ui.set_clip_rect(ctrl_rect);
            egui::ScrollArea::vertical()
                .id_salt("split_controls")
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("Split hive {hive_no}"))
                            .strong()
                            .color(colors::readable(ui, Color32::from_rgb(240, 210, 120))),
                    );
                    ui.label(
                        RichText::new(
                            "Drag frames from the hive into the nucleus box beside it, \
                     and arrange them there — brood in the middle, food to the \
                     sides. Drag a frame back to return it. Half the bees go with \
                     the nucleus; the queen stays behind.",
                        )
                        .weak(),
                    );
                    ui.separator();

                    // The frame currently in the comb detail.
                    ui.label(RichText::new(format!("Viewing frame {}", sel + 1)).strong());
                    ui.label(
                        RichText::new(format!(
                            "{} honey · {} nectar",
                            units::honey_mass(honey as f32),
                            units::honey_mass(nectar as f32)
                        ))
                        .weak(),
                    );
                    if let Some(slot) = sel_slot {
                        ui.label(RichText::new(format!("In nucleus slot {}", slot + 1)).weak());
                    }
                    ui.separator();

                    // What the nucleus is getting.
                    ui.label(
                        RichText::new(format!("Nucleus: {}/{} frames", lifted.len(), slots.len()))
                            .strong(),
                    );
                    ui.label(
                        RichText::new(if lifted.is_empty() {
                            "Empty — all foundation. Drag frames across to stock it.".to_string()
                        } else if brood == 0 {
                            "No brood — it can't raise a queen without one.".to_string()
                        } else {
                            format!(
                                "{} of brood — {} cells",
                                units::frames_of_brood(brood as f32),
                                units::brood_cells(brood as f32)
                            )
                        })
                        .weak(),
                    );
                    if ui
                        .add_enabled(!lifted.is_empty(), egui::Button::new("↩ Return all frames"))
                        .clicked()
                    {
                        send_home = true;
                    }
                    ui.separator();

                    // Optionally buy the nucleus a laying queen, at a chosen grade.
                    let afford_queen = wallet >= QUEEN_COST;
                    ui.add_enabled(
                        afford_queen,
                        egui::Checkbox::new(&mut self.split_buy_queen, "Buy a laying queen"),
                    );
                    ui.add_enabled_ui(self.split_buy_queen && afford_queen, |ui| {
                        for grade in QueenGrade::ALL {
                            if ui
                                .add_enabled(
                                    wallet >= grade.cost(),
                                    egui::RadioButton::new(
                                        self.split_queen_grade == grade,
                                        format!("{} (${})", grade.name(), grade.cost()),
                                    ),
                                )
                                .on_hover_text(queen_grade_blurb(grade))
                                .clicked()
                            {
                                self.split_queen_grade = grade;
                            }
                        }
                    });
                    // A grade the wallet can no longer stand falls back to Standard.
                    if wallet < self.split_queen_grade.cost() {
                        self.split_queen_grade = QueenGrade::Standard;
                    }
                    ui.label(
                RichText::new(if self.split_buy_queen && afford_queen {
                    "The nucleus starts with a laying queen."
                } else {
                    "Queenless — it rears a daughter of this hive's queen in ~half a season."
                })
                .weak(),
            );
                    ui.separator();

                    match &ready {
                        Ok(()) => {
                            if ui.button("🐝 Split off the nucleus").clicked() {
                                do_split = true;
                            }
                        }
                        Err(reason) => {
                            ui.add_enabled(false, egui::Button::new("🐝 Split off the nucleus"));
                            ui.label(
                                RichText::new(*reason)
                                    .color(colors::readable(ui, Color32::from_rgb(220, 130, 110))),
                            );
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
        });

        // Deferred stack work, now the child UI's borrows are done.
        self.apply_split_event(parent_event, &eligible);
        self.apply_split_event(nuc_event, &eligible);
        if send_home {
            self.split_slots = [None; FRAMES_PER_BOX];
        }

        if cancel {
            self.split_slots = [None; FRAMES_PER_BOX];
            self.split_buy_queen = false;
            self.view = GuiView::Yard;
            return;
        }
        if do_split {
            let slots = std::mem::replace(&mut self.split_slots, [None; FRAMES_PER_BOX]);
            let buy = self.split_buy_queen.then_some(self.split_queen_grade);
            self.queue_selected(crate::app::keepers::Work::Split {
                slots: slots.to_vec(),
                queen: buy,
            });
            self.split_buy_queen = false;
            self.view = GuiView::Yard;
        }
    }

    /// Apply a click or drop on either stack of the split view. Moves into, out
    /// of and within the nucleus only rearrange [`Self::split_slots`]; a frame
    /// dragged between two parent slots is a real frame move, as anywhere else.
    fn apply_split_event(&mut self, event: Option<stack::StackEvent>, eligible: &[usize]) {
        let Some(event) = event else { return };
        let lifted = |slots: &[Option<usize>], fi: usize| slots.contains(&Some(fi));
        match event {
            // Inspecting a nucleus frame shows it from the parent, where it
            // still really hangs until the split goes ahead.
            stack::StackEvent::Select(f) if f.hive == SPLIT_NUC => {
                if let Some(Some(fi)) = self.split_slots.get(f.frame) {
                    self.app.current_hive_mut().selected_frame = *fi;
                }
            }
            stack::StackEvent::Swap { src, dst } if dst.hive == SPLIT_NUC => {
                if dst.frame >= FRAMES_PER_BOX {
                    return;
                }
                if src.hive == SPLIT_NUC {
                    if src.frame < FRAMES_PER_BOX {
                        self.split_slots.swap(src.frame, dst.frame);
                    }
                } else if src.hive != self.app.sel_hive {
                    self.app
                        .set_toast("Only frames from the hive being split can go in the nucleus");
                } else if !eligible.contains(&src.frame) {
                    self.app.set_toast("Bare foundation — nothing to move");
                } else if !lifted(&self.split_slots, src.frame) {
                    // Whatever frame was in the slot goes home to the parent.
                    self.split_slots[dst.frame] = Some(src.frame);
                }
            }
            stack::StackEvent::Swap { src, .. } if src.hive == SPLIT_NUC => {
                if let Some(slot) = self.split_slots.get_mut(src.frame) {
                    *slot = None;
                }
            }
            // A parent-to-parent move can't touch a frame that is out in the
            // nucleus, or the slot it's hung in would point at the wrong comb.
            stack::StackEvent::Swap { src, dst }
                if lifted(&self.split_slots, src.frame) || lifted(&self.split_slots, dst.frame) =>
            {
                self.app
                    .set_toast("That frame is in the nucleus — drag it back first");
            }
            other => self.apply_stack_event(Some(other)),
        }
    }

    /// Apply whatever the player just did to a hive stack: bring a clicked frame
    /// into view, or carry a dragged one to the slot it was dropped on.
    ///
    /// Every stack in every view funnels through here, so a frame behaves the
    /// same whether it is dragged within one hive, across the frame bench into
    /// another colony, or in the middle of setting up a split. The sim has the
    /// final say on whether a swap is allowed (see [`App::move_frame`]); its
    /// refusal is surfaced as a toast rather than silently ignored.
    fn apply_stack_event(&mut self, event: Option<stack::StackEvent>) {
        match event {
            Some(stack::StackEvent::Select(f)) => {
                let hives = self.app.current_apiary().hives.len();
                if f.hive < hives {
                    // Reaching into another colony's stack — which the bench
                    // and the split view both allow — is opening a different
                    // hive, so its interior starts fresh.
                    self.select_hive(f.hive);
                    if f.frame < self.app.current_hive().frames.len() {
                        self.app.current_hive_mut().selected_frame = f.frame;
                    }
                }
            }
            Some(stack::StackEvent::Swap { src, dst }) => {
                match self.app.work_target(self.app.sel_apiary, dst.hive) {
                    Ok(other) => self.app.queue_work(
                        self.app.sel_apiary,
                        src.hive,
                        crate::app::keepers::Work::SwapFrame {
                            from: src.frame,
                            other,
                            to: dst.frame,
                        },
                    ),
                    Err(why) => self.app.set_toast(why),
                }
            }
            Some(stack::StackEvent::MoveBox { src, dst }) => {
                match self.app.work_target(self.app.sel_apiary, dst.hive) {
                    Ok(other) => self.app.queue_work(
                        self.app.sel_apiary,
                        src.hive,
                        crate::app::keepers::Work::MoveBox {
                            from: src.box_i,
                            other,
                            to: dst.box_i,
                        },
                    ),
                    Err(why) => self.app.set_toast(why),
                }
            }
            Some(stack::StackEvent::StoreFrame { src }) => {
                self.app
                    .queue_store_frame(self.app.sel_apiary, src.hive, src.frame);
            }
            Some(stack::StackEvent::RestoreFrame {
                apiary,
                stored,
                dst,
            }) => {
                if apiary != self.app.sel_apiary {
                    self.app.set_toast("Stored frames must stay at their yard");
                } else {
                    self.app
                        .queue_restore_frame(apiary, dst.hive, dst.frame, stored);
                }
            }
            None => {}
        }
    }

    /// The frame bench: every hive in the yard stood side by side as a side-on
    /// stack, so a frame can be dragged out of one colony and into another.
    ///
    /// This is the everyday work of a yard — a frame of brood moved across to
    /// prop up a weak colony, a heavy honey frame spread around, a drawn comb
    /// given to a hive still on foundation — and it is awkward to express as
    /// anything but picking the frame up and putting it down somewhere else.
    fn draw_bench(&mut self, ui: &mut egui::Ui) {
        let n = self.app.current_apiary().hives.len();
        if n == 0 {
            ui.label("No colonies at this yard. Stored frames remain available.");
            let mut event = None;
            egui::ScrollArea::vertical()
                .id_salt("empty-yard-stored-frames")
                .show(ui, |ui| self.frame_storage_panel(ui, &mut event));
            self.apply_stack_event(event);
            return;
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Frame bench")
                    .strong()
                    .color(colors::readable(ui, Color32::from_rgb(240, 210, 120))),
            );
            ui.label(
                RichText::new(
                    "Drag a frame onto another slot to swap the two, or a box by its label to \
                     restack it \u{2014} within a hive or across to its neighbour. The frame you \
                     click is drawn below.",
                )
                .weak(),
            );
        });

        // Hives get a readable column each and scroll sideways once the yard
        // outgrows the window, rather than being squeezed to slivers.
        let avail = ui.available_rect_before_wrap();
        // The lower half of the bench is given to the frame under the cursor's
        // last click, drawn cell for cell: a strip of colour down a stack says
        // how full a frame is, but not whether that brood is worth carrying
        // across, which is the whole reason for picking it up.
        let preview_h = if avail.height() > 320.0 {
            (avail.height() * 0.42).clamp(140.0, 360.0)
        } else {
            0.0
        };
        let col_w = (avail.width() / (n + 1) as f32).clamp(130.0, 280.0);
        let col_h = (avail.height() - preview_h - 6.0).max(80.0);
        let sel = self.app.sel_hive;
        let time = self.anim_time();
        let mut event = None;
        egui::ScrollArea::horizontal()
            .id_salt("bench")
            .max_height(col_h)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(260.0, col_h),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_size(vec2(260.0, col_h));
                            egui::ScrollArea::vertical()
                                .id_salt("stored-frames")
                                .max_height(col_h)
                                .show(ui, |ui| self.frame_storage_panel(ui, &mut event));
                        },
                    );
                    let app = &self.app;
                    for (hi, hive) in app.current_apiary().hives.iter().enumerate() {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(col_w, col_h), egui::Sense::hover());
                        let caption = format!(
                            "{}Hive {} \u{00b7} {} bees",
                            if hi == sel { "\u{25b8} " } else { "" },
                            hi + 1,
                            units::bee_count(hive.population() as f32)
                        );
                        let opts = stack::StackOpts {
                            hive: hi,
                            vacant: None,
                            verdict: None,
                            caption: Some(caption),
                            draggable: true,
                            time: Some(time),
                        };
                        if let Some(ev) = stack::draw_stack(ui, rect, hive, &opts) {
                            event = Some(ev);
                        }
                    }
                });
            });
        self.apply_stack_event(event);

        // The selected frame, full size, under the stacks. Stack clicks set the
        // selection (see `apply_stack_event`), so this always shows the frame
        // the player last reached for.
        let rest = ui.available_rect_before_wrap();
        if preview_h > 0.0 && rest.height() > 60.0 {
            let hive = self.app.current_hive();
            let caption = format!(
                "Hive {} \u{00b7} frame {} of {}",
                self.app.sel_hive + 1,
                hive.selected_frame + 1,
                hive.frames.len()
            );
            comb::draw_comb(ui, &self.app, self.sub_tick(), rest);
            // Over the comb's own "Frame n/m" label, which hive it came out of.
            ui.painter().text(
                rest.right_top() + vec2(-8.0, 6.0),
                egui::Align2::RIGHT_TOP,
                caption,
                egui::FontId::proportional(12.0),
                Color32::from_rgb(200, 175, 130),
            );
        }
    }

    /// Settle the view after the game underneath has been swapped out — loaded
    /// from a slot, or started fresh. The camera was framing a landscape that no
    /// longer exists and the open view may be looking at a hive that is gone, so
    /// both go back to the map over the player's first apiary.
    fn on_game_changed(&mut self) {
        self.harvest = None;
        self.stored_harvest = None;
        self.stored_discard = None;
        self.pending_work = None;
        self.skipping = None;
        self.view = GuiView::Overworld;
        self.split_slots = [None; FRAMES_PER_BOX];
        self.split_buy_queen = false;
        let (fx, fy) = self
            .app
            .apiaries
            .first()
            .map(|a| a.pos)
            .unwrap_or(self.app.world.hive_pos);
        self.cam = cam_on(fx, fy);
        self.world_size = 12.0;
    }

    /// The save-before-quitting prompt, raised when the window manager asks us
    /// to close. Mirrors the TUI's quit prompt so a run can't be lost to a stray
    /// click on the window's close button.
    fn quit_window(&mut self, ctx: &egui::Context) {
        if !self.quit_prompt {
            return;
        }
        let mut choice: Option<bool> = None; // Some(save?) once answered
        let mut cancel = false;

        layout::window(ctx, "Leave the apiary?", 440.0)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label("The colony keeps going while you're away — but only if you save.");
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui.button("💾 Save & quit").clicked() {
                        choice = Some(true);
                    }
                    if ui.button("Quit without saving").clicked() {
                        choice = Some(false);
                    }
                    if ui.button("Keep playing").clicked() {
                        cancel = true;
                    }
                });
            });

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }
        if cancel {
            self.quit_prompt = false;
            return;
        }
        if let Some(save) = choice {
            if save && !self.app.save_to_slot(crate::app::SaveSlot::Quick) {
                return;
            }
            self.app.running = false;
            self.quit_prompt = false;
            // Let the close request we send through go unintercepted this time.
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn banner_row(&self, ui: &mut egui::Ui) {
        let text = if let Some((level, msg)) = self.app.banner() {
            let (color, icon) = msg_style(level);
            RichText::new(format!("{icon} {msg}")).color(colors::readable(ui, color))
        } else {
            RichText::new("")
        };
        let full = text.text().to_owned();
        ui.add_sized(
            vec2(ui.available_width(), 20.0),
            egui::Label::new(text).truncate(),
        )
        .on_hover_text(full);
    }

    /// The comb key: one swatch, one name and one line of explanation for every
    /// class of cell a frame can hold, in the order a frame fills.
    ///
    /// The swatches are [`crate::comb_palette::CellClass::swatch`] — the very
    /// colours the comb and the frame strips are painted in — so a key that has
    /// drifted out of step with the picture is not something that can happen
    /// here. Pollen gets a row of its own flowers under it, because a pollen
    /// cell is the one class with no single colour: it takes the hue of
    /// whatever the colony was working.
    fn legend_window(&mut self, ctx: &egui::Context) {
        if !self.legend_open {
            return;
        }
        let mut open = self.legend_open;
        layout::window(ctx, "🔑 Comb key", 460.0)
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                for class in crate::comb_palette::ALL_CLASSES {
                    ui.horizontal_wrapped(|ui| {
                        swatch(ui, class.swatch());
                        ui.label(RichText::new(class.label()).strong());
                        ui.label(RichText::new(format!("— {}", class.note())).weak());
                    });
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    for s in crate::pollen::LEGEND {
                        swatch(ui, crate::pollen::band(crate::pollen::species_hue(s)));
                    }
                    ui.label(
                        RichText::new("pollen takes the colour of the flower it came off").weak(),
                    );
                });
                ui.label(
                    RichText::new(
                        "Hover any cell on the frame to read what is in it, and how old the \
                         comb is.",
                    )
                    .weak(),
                );
            });
        self.legend_open = open;
    }

    /// The flow calendar (ROADMAP §8): each flower's nectar, month by month,
    /// in one region, shaded on one scale for the whole island so regions
    /// compare at a glance.
    fn calendar_window(&mut self, ctx: &egui::Context) {
        use crate::sim::calendar::FlowCalendar;
        use crate::sim::{Honey, Month, Region};
        if !self.calendar_open {
            return;
        }
        let key = (self.app.world.seed, self.app.worldgen_count);
        if self.calendar.as_ref().is_none_or(|(k, _)| *k != key) {
            self.calendar = Some((key, FlowCalendar::build(&self.app.world)));
        }
        let Some((_, cal)) = self.calendar.as_ref() else {
            return;
        };
        let here = self.app.current_apiary().region();
        let mut region = self.calendar_region.unwrap_or(here);
        let now = self.app.clock.month() as usize;
        let mut open = self.calendar_open;
        layout::long_window(ctx, "📅 Flow calendar", 680.0)
            .open(&mut open)
            .vscroll(false)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::ComboBox::from_label("Region")
                    .selected_text(region.name())
                    .show_ui(ui, |ui| {
                        for r in Region::ALL {
                            let label = if r == here {
                                format!("{} (this apiary)", r.name())
                            } else {
                                r.name().to_string()
                            };
                            ui.selectable_value(&mut region, r, label);
                        }
                    });
                ui.label(
                    RichText::new(
                        "Nectar each flower offers across the region's flowering ground. \
                         Shading is on one scale for the whole island.",
                    )
                    .weak(),
                );
                ui.separator();
                let flow = cal.region(region);
                let h = ui.text_style_height(&egui::TextStyle::Body).max(20.0);
                let cell = vec2(h * 1.6, h);
                let shade = |ui: &mut egui::Ui, c: (u8, u8, u8), v: f32, tip: String| {
                    let (rect, resp) = ui.allocate_exact_size(cell, egui::Sense::hover());
                    let a = (v.clamp(0.0, 1.0).sqrt() * 255.0) as u8;
                    ui.painter().rect_filled(
                        rect,
                        2.0,
                        Color32::from_rgba_unmultiplied(c.0, c.1, c.2, a),
                    );
                    ui.painter().rect_stroke(
                        rect,
                        2.0,
                        egui::Stroke::new(0.5, Color32::from_gray(70)),
                        egui::StrokeKind::Inside,
                    );
                    resp.on_hover_text(tip);
                };
                let strength = |v: f32| match v {
                    v if v >= 0.6 => "a strong flow",
                    v if v >= 0.3 => "a fair flow",
                    v if v >= 0.08 => "a light flow",
                    v if v > 0.0 => "a trickle",
                    _ => "nothing",
                };
                let first_id = egui::Id::new(("calendar-first-month", key));
                let first = !ctx.data(|d| d.get_temp::<bool>(first_id).unwrap_or(false));
                let focus_month = ui.button("Current month").clicked() || first;
                ctx.data_mut(|d| d.insert_temp(first_id, true));
                let peak = cal.peak().max(1e-6);
                let mut rows = Vec::new();
                for s in flow.species() {
                    let variety = Honey::ALL
                        .into_iter()
                        .find(|h| h.species() == Some(s) && *h != Honey::Blend);
                    let name = variety.map_or_else(
                        || s.name().to_owned(),
                        |kind| format!("{} ×{:.1}", s.name(), kind.price_mul()),
                    );
                    rows.push((
                        name,
                        s.color(),
                        std::array::from_fn::<f32, 12, _>(|m| flow.nectar(s, m) / peak),
                        false,
                    ));
                }
                if rows.is_empty() {
                    ui.label("No nectar flowers here");
                }
                rows.push((
                    "All nectar".into(),
                    (240, 190, 70),
                    std::array::from_fn(|m| flow.total(m) / cal.peak_total().max(1e-6)),
                    true,
                ));
                rows.push((
                    "Pollen".into(),
                    (200, 160, 220),
                    std::array::from_fn(|m| flow.pollen(m) / cal.peak_pollen().max(1e-6)),
                    true,
                ));
                let name_width = (ui.available_width() * 0.4).min(200.0);
                let (header, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
                let mut month_header = None;
                egui::ScrollArea::vertical()
                    .id_salt("calendar_rows")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.vertical(|ui| {
                                ui.set_width(name_width);
                                for (name, _, _, total) in &rows {
                                    let text = if *total {
                                        RichText::new(name).strong()
                                    } else {
                                        RichText::new(name)
                                    };
                                    ui.add_sized(
                                        vec2(name_width, h),
                                        egui::Label::new(text).truncate(),
                                    )
                                    .on_hover_text(format!(
                                        "{name}\nVarietal honey needs at least 70% of its flower."
                                    ));
                                }
                            });
                            let mut columns =
                                egui::ScrollArea::horizontal().id_salt("calendar_columns");
                            if focus_month {
                                columns = columns.horizontal_scroll_offset(
                                    (now as f32 * (cell.x + 3.0) - ui.available_width() * 0.5
                                        + cell.x * 0.5)
                                        .max(0.0),
                                );
                            }
                            let output = columns.show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                                    for (name, color, values, total) in &rows {
                                        ui.horizontal(|ui| {
                                    for (m, &value) in values.iter().enumerate() {
                                        let month = Month::from_index(m as u64).name();
                                        let tip = if *total {
                                            format!(
                                                "{name} · {month}: {:.0}% of the island's best",
                                                value * 100.0
                                            )
                                        } else {
                                            format!("{name} · {month}: {}", strength(value))
                                        };
                                        shade(ui, *color, value, tip);
                                    }
                                });
                                    }
                                });
                            });
                            month_header = Some((output.inner_rect, output.state.offset.x));
                        });
                    });
                let font = egui::TextStyle::Body.resolve(ui.style());
                ui.painter().text(
                    header.left_center(),
                    egui::Align2::LEFT_CENTER,
                    "Flower / flow",
                    font.clone(),
                    ui.visuals().text_color(),
                );
                if let Some((columns, offset)) = month_header {
                    let clip = egui::Rect::from_min_max(
                        egui::pos2(columns.left(), header.top()),
                        egui::pos2(columns.right(), header.bottom()),
                    )
                    .intersect(ui.clip_rect());
                    let painter = ui.painter().with_clip_rect(clip);
                    for m in 0..12 {
                        let rect = egui::Rect::from_min_size(
                            egui::pos2(
                                columns.left() - offset + m as f32 * (cell.x + 3.0),
                                header.top(),
                            ),
                            cell,
                        );
                        if m == now {
                            painter.rect_filled(rect, 2.0, ui.visuals().selection.bg_fill);
                        }
                        painter.text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            &Month::from_index(m as u64).name()[..3],
                            font.clone(),
                            if m == now {
                                ui.visuals().selection.stroke.color
                            } else {
                                ui.visuals().text_color()
                            },
                        );
                    }
                }
            });
        self.calendar_region = (region != here).then_some(region);
        self.calendar_open = open;
    }

    /// Book hives onto a vehicle to move overnight to another apiary, and see
    /// or call off the moves already booked (ROADMAP §8).
    fn moves_window(&mut self, ctx: &egui::Context) {
        use crate::sim::Clock;
        use crate::sim::migration::Stage;
        if !self.moves_open {
            return;
        }
        let from = self.app.sel_apiary;
        let n_hives = self.app.apiaries[from].hives.len();
        if self.move_pick.0 != from || self.move_pick.1.len() != n_hives {
            self.move_pick = (from, vec![false; n_hives]);
        }
        let when = |tick: u64| {
            let c = Clock { tick };
            let (h, m) = c.hhmm();
            let days =
                tick / crate::sim::TICKS_PER_DAY - self.app.clock.tick / crate::sim::TICKS_PER_DAY;
            let day = match days {
                0 => "",
                1 => " tomorrow",
                _ => " later",
            };
            format!("{h:02}:{m:02}{day}")
        };
        let picked: Vec<usize> = (self.move_pick.1.iter().enumerate())
            .filter(|(_, on)| **on)
            .map(|(i, _)| i)
            .collect();
        let to = self
            .move_to
            .filter(|&t| t != from && t < self.app.apiaries.len());
        let est = to.map(|to| self.app.move_precheck(from, &picked, self.move_vehicle, to));
        let mut book = false;
        let mut cancel = None;
        let mut open = self.moves_open;
        let app = &self.app;
        let (pick, vehicle, dest) = (
            &mut self.move_pick.1,
            &mut self.move_vehicle,
            &mut self.move_to,
        );
        layout::window(ctx, "🚚 Move hives", 380.0)
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Hives move overnight: they are closed up at dusk, driven, and \
                         opened at the new yard at dawn. Foragers still out at dusk are \
                         lost, and the bees forage less for a day while they learn the \
                         new site.",
                    )
                    .weak(),
                );
                ui.separator();
                ui.label(RichText::new(format!("From {}", app.apiary_name(from))).strong());
                for (i, hive) in app.apiaries[from].hives.iter().enumerate() {
                    let label =
                        format!("Hive {} · {}", i + 1, units::bees(hive.population() as f32));
                    if hive.bound_for.is_some() {
                        ui.add_enabled(false, egui::Checkbox::new(&mut true, label))
                            .on_disabled_hover_text("Already booked on a move");
                    } else {
                        ui.checkbox(&mut pick[i], label);
                    }
                }
                ui.add_space(4.0);
                egui::ComboBox::from_label("Vehicle")
                    .selected_text(
                        app.vehicles
                            .get(*vehicle)
                            .map_or("—".to_string(), |v| v.name().to_string()),
                    )
                    .show_ui(ui, |ui| {
                        for (i, v) in app.vehicles.iter().enumerate() {
                            let busy = app.moves.iter().any(|m| m.vehicle == i);
                            let text = format!(
                                "{} ({} hives){}",
                                v.name(),
                                v.capacity(),
                                if busy { " · booked" } else { "" }
                            );
                            ui.selectable_value(vehicle, i, text);
                        }
                    });
                egui::ComboBox::from_label("To")
                    .selected_text(
                        to.map_or("choose an apiary".to_string(), |t| app.apiary_name(t)),
                    )
                    .show_ui(ui, |ui| {
                        for t in (0..app.apiaries.len()).filter(|&t| t != from) {
                            let text = format!(
                                "{} · room for {}",
                                app.apiary_name(t),
                                app.apiaries[t].room()
                            );
                            ui.selectable_value(dest, Some(t), text);
                        }
                    });
                match &est {
                    None => {
                        ui.label(RichText::new("Choose where to move them").weak());
                    }
                    Some(Err(why)) => {
                        ui.label(
                            RichText::new(why)
                                .color(colors::readable(ui, Color32::from_rgb(230, 150, 90))),
                        );
                    }
                    Some(Ok(e)) => {
                        ui.label(format!(
                            "{:.0} km by road · ${} fuel · leaves {} · opens {}",
                            e.km,
                            e.cost,
                            when(e.depart),
                            when(e.arrive)
                        ));
                    }
                }
                if ui
                    .add_enabled(matches!(est, Some(Ok(_))), egui::Button::new("Book"))
                    .clicked()
                {
                    book = true;
                }
                if !app.moves.is_empty() {
                    ui.separator();
                    for mv in &app.moves {
                        let v = app.vehicles.get(mv.vehicle).map_or("?", |v| v.name());
                        ui.horizontal_wrapped(|ui| {
                            let route = format!(
                                "{v}: {} hive{} {} → {}",
                                mv.hives,
                                if mv.hives == 1 { "" } else { "s" },
                                app.apiary_name(mv.from),
                                app.apiary_name(mv.to)
                            );
                            match &mv.stage {
                                Stage::Booked => {
                                    ui.label(format!("{route} · leaves at dusk"));
                                    if ui.small_button("Cancel").clicked() {
                                        cancel = Some(mv.id);
                                    }
                                }
                                Stage::OnRoad { arrive, .. } => {
                                    ui.label(format!(
                                        "{route} · on the road, opens {}",
                                        when(*arrive)
                                    ));
                                }
                            }
                        });
                    }
                }
            });
        self.moves_open = open;
        if book
            && let Some(to) = to
            && self
                .app
                .book_move(from, &picked, self.move_vehicle, to)
                .is_ok()
        {
            self.move_pick.1.fill(false);
        }
        if let Some(id) = cancel {
            self.app.cancel_move(id);
        }
    }

    /// Swarms, wild colonies and bait hives the player knows of, the trips to
    /// catch them, and the jobs booked (ROADMAP §12).
    fn wild_window(&mut self, ctx: &egui::Context) {
        use crate::sim::wild::JobKind;
        if !self.wild_open {
            return;
        }
        let mut open = self.wild_open;
        let mut book = None;
        let mut cancel = None;
        let mut goto = None;
        let app = &self.app;
        let now = app.clock.tick;
        let warn = Color32::from_rgb(230, 150, 90);
        let km = |p: (i32, i32)| {
            let (ai, d) = app.nearest_yard(p);
            format!(
                "{:.1} km from {}",
                d as f32 * crate::sim::tasmania::KM_PER_HEX,
                app.apiary_name(ai)
            )
        };
        let job_button = |ui: &mut egui::Ui, label: &str, kind: JobKind| -> bool {
            tile_menu::job_button(ui, app, label, kind)
        };
        layout::window(ctx, "🐝 Wild colonies", 420.0)
            .open(&mut open)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Feral colonies live in hollow trees and walls, and throw swarms in \
                         spring that hang for a day or three before moving on. You notice \
                         them near your yards and where your foragers work, or by going to \
                         look. Trips leave from {} and are done one after another, in \
                         daylight.",
                        app.apiary_name(app.sel_apiary)
                    ))
                    .weak(),
                );
                ui.scope(|ui| {
                    ui.separator();
                    ui.label(RichText::new("Swarms").strong());
                    let mut any = false;
                    for s in &app.wild.swarms {
                        let Some(seen) = s.seen else { continue };
                        any = true;
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .small_button("📍")
                                .on_hover_text("Show on the map")
                                .clicked()
                            {
                                goto = Some(s.pos);
                            }
                            let whose = if s.from_player { "Your swarm" } else { "Swarm" };
                            ui.label(format!(
                                "{whose} · {} · {} · {}",
                                units::bees(seen.bees),
                                km(s.pos),
                                seen.ago(now)
                            ));
                            if job_button(ui, "Catch", JobKind::Catch(s.id)) {
                                book = Some(JobKind::Catch(s.id));
                            }
                        });
                    }
                    if !any {
                        ui.label(RichText::new("None seen").weak());
                    }
                    ui.separator();
                    if let Some(kind) = incidents::panel(ui, app) {
                        book = Some(kind);
                    }
                    ui.separator();
                    ui.label(RichText::new("Wild colonies").strong());
                    let mut any = false;
                    for c in &app.wild.colonies {
                        let Some(seen) = c.seen else { continue };
                        any = true;
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .small_button("📍")
                                .on_hover_text("Show on the map")
                                .clicked()
                            {
                                goto = Some(c.pos);
                            }
                            ui.label(format!(
                                "Colony · {} · {} · {}",
                                units::bees(seen.bees),
                                km(c.pos),
                                seen.ago(now)
                            ));
                            if job_button(ui, "Cut out", JobKind::CutOut(c.id)) {
                                book = Some(JobKind::CutOut(c.id));
                            }
                        });
                    }
                    if !any {
                        ui.label(RichText::new("None found yet").weak());
                    }
                    ui.separator();
                    ui.label(RichText::new("Bait hives").strong());
                    if app.wild.baits.is_empty() {
                        ui.label(RichText::new("None set out").weak());
                    }
                    for b in &app.wild.baits {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .small_button("📍")
                                .on_hover_text("Show on the map")
                                .clicked()
                            {
                                goto = Some(b.pos);
                            }
                            let state = if b.seen_full {
                                "bees going in and out"
                            } else {
                                "empty when last seen"
                            };
                            ui.label(format!("Bait hive · {} · {state}", km(b.pos)));
                            if job_button(ui, "Collect", JobKind::CollectBait(b.id)) {
                                book = Some(JobKind::CollectBait(b.id));
                            }
                        });
                    }
                    ui.separator();
                    let c = app.cursor;
                    ui.label(RichText::new(format!("At the cursor ({}, {})", c.0, c.1)).strong());
                    ui.horizontal_wrapped(|ui| {
                        if job_button(ui, "Explore here", JobKind::Explore(c)) {
                            book = Some(JobKind::Explore(c));
                        }
                        if job_button(ui, "Set a bait hive here", JobKind::PlaceBait(c)) {
                            book = Some(JobKind::PlaceBait(c));
                        }
                    });
                    ui.separator();
                    ui.label(RichText::new("Booked").strong());
                    ui.label("New trips are listed in Keepers, alongside your other work.");
                    if app.jobs.is_empty() {
                        ui.label(RichText::new("Nothing booked").weak());
                    }
                    for j in &app.jobs {
                        ui.horizontal_wrapped(|ui| {
                            let verb = j.kind.verb();
                            if j.starts <= now {
                                ui.label(format!("{verb} · under way, done {}", app.when(j.ends)));
                            } else {
                                ui.label(format!("{verb} · done {}", app.when(j.ends)));
                                if ui.small_button("Cancel").clicked() {
                                    cancel = Some(j.id);
                                }
                            }
                        });
                    }
                });
                if app.wallet < crate::sim::wild::BAIT_COST {
                    ui.label(
                        RichText::new("Short of money for most trips")
                            .color(colors::readable(ui, warn)),
                    );
                }
            });
        self.wild_open = open;
        if let Some(kind) = book {
            self.app.queue_wild_work(kind);
        }
        if let Some(id) = cancel {
            self.app.cancel_job(id);
        }
        if let Some(p) = goto {
            self.app.cursor = p;
            self.cam = cam_on(p.0, p.1);
        }
    }

    /// The map's tile menu: the trips that can be booked to one tile (see
    /// [`tile_menu`]). Only over the map.
    fn tile_menu_window(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.tile_menu else { return };
        if self.view != GuiView::Overworld {
            self.tile_menu = None;
            return;
        }
        let action = tile_menu::show(ctx, &self.app, menu);
        self.on_tile_menu(menu, action);
    }

    /// Carry out what the player chose from the tile menu, and close it unless
    /// they chose nothing.
    fn on_tile_menu(&mut self, menu: tile_menu::TileMenu, action: Option<tile_menu::MenuAction>) {
        self.tile_menu = match action {
            None => Some(tile_menu::TileMenu {
                fresh: false,
                ..menu
            }),
            Some(tile_menu::MenuAction::Book(kind)) => {
                self.app.queue_wild_work(kind);
                None
            }
            Some(tile_menu::MenuAction::Look) => {
                self.app.cursor = menu.tile;
                self.app.resource_tile = Some(menu.tile);
                self.view = GuiView::Forage;
                None
            }
            Some(tile_menu::MenuAction::Close) => None,
        };
    }

    /// The colony event log: the selected hive's rolling history of notices and
    /// alerts, newest first with an in-game timestamp. The TUI's `L` overlay.
    fn log_window(&mut self, ctx: &egui::Context) {
        if !self.log_open {
            return;
        }
        if self.app.current_apiary().hives.is_empty() {
            layout::window(ctx, "📜 Colony log", 420.0)
                .open(&mut self.log_open)
                .show(ctx, |ui| {
                    ui.label("No hive selected in this yard.");
                });
            return;
        }
        use crate::sim::Clock;

        let mut open = self.log_open;
        let hive_no = self.app.sel_hive + 1;
        let entries: Vec<(u64, MsgLevel, String)> = self
            .app
            .current_hive()
            .log
            .iter()
            .rev()
            .map(|e| (e.tick, e.level, e.text.clone()))
            .collect();

        layout::window(ctx, "📜 Colony log", 420.0)
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!("Hive {hive_no} — newest first"))
                        .strong()
                        .color(colors::readable(ui, Color32::from_rgb(240, 210, 120))),
                );
                ui.separator();
                if entries.is_empty() {
                    ui.label(
                        RichText::new("No events yet — the colony's history will appear here.")
                            .weak(),
                    );
                    return;
                }
                ui.scope(|ui| {
                    for (tick, level, text) in &entries {
                        let c = Clock { tick: *tick };
                        let (hh, mm) = c.hhmm();
                        let stamp = format!(
                            "{} {} {hh:02}:{mm:02}",
                            c.month().short(),
                            c.day_of_month() + 1
                        );
                        let (color, icon) = msg_style(*level);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("{stamp:<13}")).weak().monospace());
                            ui.label(
                                RichText::new(format!("{icon} {text}"))
                                    .color(colors::readable(ui, color)),
                            );
                        });
                    }
                });
            });
        self.log_open = open;
    }

    /// A transient status line (the sim's toast) drawn along the bottom, so the
    /// GUI shows the same buy/sell/split feedback the TUI does.
    fn toast_overlay(&self, ui: &egui::Ui) {
        let Some(msg) = self.app.toast() else {
            return;
        };
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("gui_toast"),
        ));
        let rect = ui.max_rect();
        let anchor = egui::pos2(rect.center().x, rect.bottom() - 28.0);
        let galley = painter.layout_no_wrap(
            msg.to_string(),
            egui::FontId::proportional(16.0),
            Color32::from_rgb(240, 235, 220),
        );
        let pad = vec2(12.0, 6.0);
        let bg = egui::Rect::from_center_size(anchor, galley.size() + pad * 2.0);
        painter.rect_filled(bg, 6.0, Color32::from_rgba_unmultiplied(20, 22, 30, 220));
        painter.galley(bg.min + pad, galley, Color32::WHITE);
    }
}

impl eframe::App for GuiApp {
    /// Non-drawing per-frame work: read input and advance the simulation.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Intercept the window's close button so an unsaved run can't be lost:
        // cancel the close and raise the save-or-discard prompt instead. Once
        // the player has answered, `quitting` lets the real close through.
        if !self.quitting && ctx.input(|i| i.viewport().close_requested()) {
            self.quit_prompt = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.report_timings();
        if let Some(failed) = crate::storage::take_failure() {
            self.app.set_toast(failed);
        }
        #[cfg(target_arch = "wasm32")]
        UNSAVED.store(
            self.app.has_unsaved_progress() || crate::storage::writes_pending(),
            std::sync::atomic::Ordering::Relaxed,
        );
        self.handle_input(ctx);
        self.drive();
        self.schedule_repaint(ctx);
    }

    /// Draw the current frame.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let _ = self.draw(ui);
    }
}

impl GuiApp {
    /// Lay out and draw the whole window: the top bar, the status panel, the
    /// view in the middle and the floating windows over it. Split out of
    /// [`eframe::App::ui`] so a headless test can run a real frame without an
    /// [`eframe::Frame`] to hand. Returns the rectangle the view in the middle
    /// was given, which is what the panels around it are there to leave room
    /// for.
    fn draw(&mut self, ui: &mut egui::Ui) -> egui::Rect {
        colors::configure(ui.ctx());
        if self.app.current_apiary().hives.is_empty()
            && matches!(self.view, GuiView::Comb | GuiView::Split)
        {
            self.view = GuiView::Yard;
        }
        // The drawing settings are read by the bee art itself, several views
        // down, so they are left where it can find them rather than threaded
        // through every view's arguments.
        bee::set_sprites(ui.ctx(), self.settings.bee_sprites);
        egui::Panel::top("timebar").show(ui, |ui| self.top_bar(ui));
        egui::Panel::top("colony_banner").show(ui, |ui| self.banner_row(ui));

        // The status panel is the player's instrument board, but it is also
        // 248 px of a 900 px window, so it drags to taste between 200 and
        // 420 px and folds away to a thin bar with a `»` on it. The two states
        // are separate panels so the collapsed one can be a fixed sliver.
        if self.status_open {
            egui::Panel::right("status")
                .resizable(true)
                .default_size(248.0)
                .min_size(200.0)
                .max_size(420.0)
                .show(ui, |ui| {
                    if ui
                        .button("\u{bb}")
                        .on_hover_text("Fold the status panel away")
                        .clicked()
                    {
                        self.status_open = false;
                    }
                    // A hive's panel runs well past a laptop screen's height,
                    // and the controls at the foot of it were out of reach.
                    egui::ScrollArea::vertical()
                        .id_salt("status_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.status_panel(ui));
                });
        } else {
            egui::Panel::right("status_tab")
                .resizable(false)
                .exact_size(26.0)
                .show(ui, |ui| {
                    if ui
                        .button("\u{ab}")
                        .on_hover_text("Bring the status panel back")
                        .clicked()
                    {
                        self.status_open = true;
                    }
                });
        }

        let central = egui::CentralPanel::default().show(ui, |ui| {
            match self.view {
                GuiView::Overworld => {
                    // The zoom-out floor frames the whole island in the current
                    // viewport (with a slim ocean border); clamp before drawing so
                    // you can never pull back into an empty sea.
                    self.min_zoom =
                        fit_zoom(ui.available_size(), self.app.world.w, self.app.world.h)
                            .min(MAX_ZOOM);
                    self.world_size = self.world_size.clamp(self.min_zoom, MAX_ZOOM);
                    let sub = self.sub_tick();
                    let out = world::draw_overworld(
                        ui,
                        &self.app,
                        &mut world::MapCaches {
                            overview: &mut self.overview,
                            summary: &mut self.summary,
                        },
                        self.settings,
                        self.cam,
                        self.world_size,
                        sub,
                    );
                    let view = hex::HexView::new(out.center, self.cam, self.world_size);
                    self.keeper_markers(ui, &view);
                    self.app.watched = Some(out.watched);

                    // Drag to pan: shift the camera so the grabbed point follows.
                    if out.drag_delta != Vec2::ZERO {
                        self.cam = view.panned(out.drag_delta);
                    }

                    // Scroll to zoom, keeping the tile under the pointer fixed.
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if scroll != 0.0
                        && let Some(pivot) = out.hover_pos
                    {
                        let new = (self.world_size * (scroll * 0.004).exp())
                            .clamp(self.min_zoom, MAX_ZOOM);
                        (self.cam, self.world_size) = view.zoomed(pivot, new);
                    }

                    // A marker click jumps to that apiary and opens its yard (the
                    // same as moving the cursor onto it and pressing `s`); a plain
                    // tile click moves the cursor there, and clicking the tile
                    // that's already selected opens its forage scene.
                    if let Some(menu) = out.menu {
                        self.tile_menu = Some(menu);
                        self.app.cursor = menu.tile;
                    } else if let Some(ai) = out.clicked_apiary {
                        self.app.sel_apiary = ai.min(self.app.apiaries.len().saturating_sub(1));
                        let ap = &self.app.apiaries[self.app.sel_apiary];
                        self.app.cursor = ap.pos;
                        let hives = ap.hives.len();
                        self.app.sel_hive = self.app.sel_hive.min(hives.saturating_sub(1));
                        self.view = GuiView::Yard;
                    } else if let Some(pick) = out.clicked_tile {
                        let nx = pick.0.clamp(0, self.app.world.w - 1);
                        let ny = pick.1.clamp(0, self.app.world.h - 1);
                        if (nx, ny) == self.app.cursor {
                            self.app.resource_tile = Some(self.app.cursor);
                            self.view = GuiView::Forage;
                        } else {
                            self.app.cursor = (nx, ny);
                        }
                    }
                }
                GuiView::Yard => {
                    if let Some(hi) = yard::draw_yard(ui, &self.app, self.sub_tick()) {
                        self.enter_hive(self.app.sel_apiary, hi, GuiView::Comb);
                    }
                }
                GuiView::Comb => {
                    // A side-on hive stack down the left shows which frame is in
                    // view; clicking a frame there selects it. The rest is the comb.
                    let full = ui.available_rect_before_wrap();
                    let stack_w = (full.width() * 0.22).clamp(120.0, 200.0);
                    let stack_rect = egui::Rect::from_min_max(
                        full.min,
                        egui::pos2(full.left() + stack_w, full.bottom()),
                    );
                    let comb_rect = egui::Rect::from_min_max(
                        egui::pos2(full.left() + stack_w, full.top()),
                        full.max,
                    );
                    let sub = self.sub_tick();
                    let opts = stack::StackOpts::hive(self.app.sel_hive).at(self.anim_time());
                    let ev = stack::draw_stack(ui, stack_rect, self.app.current_hive(), &opts);
                    comb::draw_comb(ui, &self.app, sub, comb_rect);
                    self.apply_stack_event(ev);
                }
                GuiView::Bench => self.draw_bench(ui),
                GuiView::Split => self.draw_split_view(ui),
                GuiView::Forage => forage::draw_forage(ui, &self.app, self.sub_tick()),
                GuiView::Operation => match operation::draw(ui, &self.app) {
                    Some(operation::OpAction::Select(i)) => self.app.op_sel = i,
                    Some(operation::OpAction::Inspect(i)) => {
                        self.app.op_sel = i;
                        self.inspect_selected();
                    }
                    Some(operation::OpAction::Feed(i)) => {
                        self.app.op_sel = i;
                        self.queue_dashboard(crate::app::keepers::Work::Feed);
                    }
                    Some(operation::OpAction::Patty(i)) => {
                        self.app.op_sel = i;
                        self.queue_dashboard(crate::app::keepers::Work::Patty);
                    }
                    Some(operation::OpAction::Open(i)) => self.open_colony(i),
                    None => {}
                },
            }
        });

        // A frame in mid-air rides above every panel, so it stays visible as it
        // crosses from one hive to the next.
        stack::draw_dragged_frame(ui, &self.app.current_apiary().hives);
        self.draw_stored_frame_drag(ui);

        // Floating windows and the transient overlays, drawn over every view.
        let ctx = ui.ctx().clone();
        self.shop_window(&ctx);
        self.settings_window(&ctx);
        self.log_window(&ctx);
        self.legend_window(&ctx);
        self.calendar_window(&ctx);
        self.moves_window(&ctx);
        self.wild_window(&ctx);
        self.tile_menu_window(&ctx);
        self.help_window(&ctx);
        self.about_window(&ctx);
        self.keepers_window(&ctx);
        self.harvest_window(&ctx);
        self.stored_harvest_window(&ctx);
        self.stored_discard_window(&ctx);
        self.work_readiness_window(&ctx);
        match self.menu.show(&ctx, &mut self.app) {
            menu::MenuAction::Quit => self.quit_prompt = true,
            menu::MenuAction::GameChanged => self.on_game_changed(),
            menu::MenuAction::None => {}
        }
        self.quit_window(&ctx);
        // Panel/window actions above may have raised a colony message; surface it
        // here — while paused `tick()` isn't running to drain it, and the next
        // tick would discard it if the player had since selected another hive.
        self.app.surface_hive_banner();
        self.toast_overlay(ui);
        central.response.rect
    }
}

/// The quick save/load keys, as the help panel shows them. The browser has
/// only Ctrl+S/Ctrl+O, as F5 there reloads the page.
const QUICK_SAVE_KEYS: &str = if cfg!(target_arch = "wasm32") {
    "Ctrl+S/Ctrl+O"
} else {
    "F5/F9"
};
const QUICK_SAVE_HINT: &str = if cfg!(target_arch = "wasm32") {
    "Save in this browser (Ctrl+S)"
} else {
    "Save to bee_save.dat (F5)"
};
const QUICK_LOAD_HINT: &str = if cfg!(target_arch = "wasm32") {
    "Restore the quick save, discarding this run (Ctrl+O)"
} else {
    "Restore the quick save, discarding this run (F9)"
};

/// A diagnostic line for the developer: the browser console on the web, stderr
/// natively.
fn dev_log(msg: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&msg.into());
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{msg}");
}

/// Launch the graphical front-end. Entry point for the `gui` binary.
#[cfg(not(target_arch = "wasm32"))]
pub fn run() -> eframe::Result {
    // eframe restores the window's last size and position itself once the
    // `persistence` feature is on (`persist_window` defaults to true). The
    // inner size below is only the fall-back for a first run on a machine with
    // nothing stored yet — a comb frame is a wide thing and the side panel
    // wants room, so a tall narrow default is the wrong shape for this game.
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Bee Simulator")
            .with_inner_size([1600.0, 1000.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Bee Simulator",
        options,
        Box::new(|_cc| Ok(Box::new(GuiApp::new()))),
    )
}

/// Whether the game has progress no save holds, refreshed every frame, so the
/// page's `beforeunload` handler can ask before the tab is closed or reloaded.
#[cfg(target_arch = "wasm32")]
static UNSAVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Have the browser ask "leave this page?" when there's unsaved progress: the
/// web stand-in for the native save-before-quitting prompt. Browsers only show
/// it once the player has interacted with the page, and use their own wording.
#[cfg(target_arch = "wasm32")]
fn warn_before_leaving(window: &web_sys::Window) {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;

    let on_leave = Closure::<dyn FnMut(web_sys::Event)>::new(|e: web_sys::Event| {
        if UNSAVED.load(std::sync::atomic::Ordering::Relaxed) {
            e.prevent_default();
            // Older browsers read the warning from `returnValue` instead.
            if let Some(e) = e.dyn_ref::<web_sys::BeforeUnloadEvent>() {
                e.set_return_value("unsaved");
            }
        }
    });
    let _ =
        window.add_event_listener_with_callback("beforeunload", on_leave.as_ref().unchecked_ref());
    // The handler lives as long as the page does.
    on_leave.forget();
}

/// Launch the graphical front-end in the browser, on the page's `#bee_canvas`
/// (see `index.html`). Entry point for the `gui` binary on wasm32.
#[cfg(target_arch = "wasm32")]
pub fn run_web() {
    use wasm_bindgen::JsCast;

    if let Some(window) = web_sys::window() {
        warn_before_leaving(&window);
    }

    let canvas = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("bee_canvas"))
        .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        .expect("index.html should have a <canvas id=\"bee_canvas\">");
    wasm_bindgen_futures::spawn_local(async move {
        // The save menu and the quick load read saves synchronously, so have
        // them all in memory before the game can ask.
        crate::storage::open().await;
        let started = eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|_cc| Ok(Box::new(GuiApp::new()))),
            )
            .await;
        if let Err(e) = started {
            dev_log(&format!("Failed to start the GUI: {e:?}"));
        }
    });
}

/// What one headless frame of a view costs the renderer.
///
/// The browser build re-uploads every mesh to the GPU every frame, so the
/// number that decides whether the game runs in a tab is *vertices per frame*
/// rather than anything about the simulation. [`crate::tests`] turns this into
/// the standing `gui_geometry_report` diagnostic; it lives here because the
/// views themselves are private to this module.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Geometry {
    /// How many bees the frame asked [`bee::add`] for.
    pub bees: usize,
    /// Of `vertices`, how many the bees themselves accounted for. The rest is
    /// the scene they stand on, which this drawing cannot move.
    ///
    /// It used to include the shadow discs the comb view dropped under its
    /// crowd; those are gone, so this is now bees and nothing else.
    pub bee_vertices: usize,
    /// The same split by tier — `[(bees, vertices); 3]`, `Full`, `Simple`,
    /// `Blob` — so that a view whose every bee is `Full` can be told from one
    /// the sprite sheet has already emptied.
    pub tiers: [(usize, usize); 3],
    /// Leaf shapes handed to the tessellator, counting into nested `Shape::Vec`
    /// rather than calling each of those one shape.
    pub shapes: usize,
    pub vertices: usize,
    /// Searches of the open frame for the cell nearest a point, and the cells
    /// those searches read. The comb's loafing drones are what asks for them.
    pub frame_scans: usize,
    pub scanned_cells: usize,
    /// Walks of the hive's work-spot list: the held cells a frame is still
    /// showing the old look of.
    pub work_spot_reads: usize,
    pub build_ms: f32,
    pub tess_ms: f32,
    /// How many times the view's geometry caches had to build the frame that
    /// was measured. Zero on a warm frame is the whole point of them.
    pub builds: usize,
    /// How many times over the frame painted the panel: see [`overdraw`].
    pub overdraw: f32,
}

/// How many times, on average, each pixel of `panel` was painted.
///
/// Vertices are what the browser build re-uploads, so they are what the rest
/// of [`Geometry`] counts — but a GPU's other bill is fill, and a scene that
/// stacks sky, hills, ground, plants and bees over one another pays it however
/// few vertices it names. This is the sum of the areas of every tessellated
/// triangle, each clipped to both `panel` and its own primitive's `clip_rect`,
/// over the area of `panel`. One full-screen rectangle is 1.0; two stacked are
/// 2.0.
///
/// Clipping is Sutherland–Hodgman against the four edges of the rect — a
/// triangle so clipped is a convex polygon of up to seven corners — and the
/// area is the shoelace formula, taken absolute because egui does not promise
/// a winding.
///
/// What it does **not** capture:
///
/// * **Blending cost.** A triangle the eye cannot see counts the same as an
///   opaque one, because this measures coverage and nothing about the colour
///   written. A pane of 5%-alpha haze over the whole scene reads as a full
///   1.0 here. That is the honest cheap version of the number.
/// * **Inked glyph pixels.** Text arrives as one quad per glyph, so a line of
///   type counts its quads' whole area, blank paper and all.
///
/// What it leaves out on purpose: depth and occlusion. There is no depth
/// buffer in this renderer — egui paints in order, back to front, and a
/// covered pixel is still a pixel the GPU wrote — so coverage genuinely *is*
/// the cost, and a figure that discounted hidden triangles would be the wrong
/// one.
///
/// This runs only where the report asks for it. A playing frame never calls
/// it, and nothing in [`geometry_drawn`] outside the measured frame does
/// either.
#[cfg(test)]
pub(crate) fn overdraw(prims: &[egui::epaint::ClippedPrimitive], panel: egui::Rect) -> f32 {
    /// The polygon cut back to the side of `keep` — one Sutherland–Hodgman
    /// pass. `inside` says which side of the edge a corner is on, and `cut`
    /// finds where a straddling edge crosses it.
    fn clip_edge(
        poly: &mut Vec<egui::Pos2>,
        scratch: &mut Vec<egui::Pos2>,
        inside: impl Fn(egui::Pos2) -> bool,
        cut: impl Fn(egui::Pos2, egui::Pos2) -> egui::Pos2,
    ) {
        scratch.clear();
        for i in 0..poly.len() {
            let cur = poly[i];
            let prev = poly[(i + poly.len() - 1) % poly.len()];
            let (cur_in, prev_in) = (inside(cur), inside(prev));
            if cur_in {
                if !prev_in {
                    scratch.push(cut(prev, cur));
                }
                scratch.push(cur);
            } else if prev_in {
                scratch.push(cut(prev, cur));
            }
        }
        std::mem::swap(poly, scratch);
    }

    let panel_area = panel.width() * panel.height();
    if panel_area <= 0.0 {
        return 0.0;
    }
    let mut covered = 0.0f64;
    let mut poly: Vec<egui::Pos2> = Vec::with_capacity(8);
    let mut scratch: Vec<egui::Pos2> = Vec::with_capacity(8);
    for cp in prims {
        let egui::epaint::Primitive::Mesh(mesh) = &cp.primitive else {
            // A paint callback draws outside the tessellator, so there is no
            // geometry here to measure. The views this report covers use none.
            continue;
        };
        // A primitive scissored to a sub-rect cannot paint a pixel outside it,
        // so the window a triangle is cut to is the narrower of the two.
        let clip = cp.clip_rect.intersect(panel);
        if !clip.is_positive() {
            continue;
        }
        for tri in mesh.indices.as_chunks::<3>().0 {
            let (a, b, c) = (
                mesh.vertices[tri[0] as usize].pos,
                mesh.vertices[tri[1] as usize].pos,
                mesh.vertices[tri[2] as usize].pos,
            );
            poly.clear();
            poly.extend_from_slice(&[a, b, c]);
            let (l, r, t, bm) = (clip.min.x, clip.max.x, clip.min.y, clip.max.y);
            let lerp_x = |p: egui::Pos2, q: egui::Pos2, x: f32| {
                let s = (x - p.x) / (q.x - p.x);
                egui::pos2(x, p.y + (q.y - p.y) * s)
            };
            let lerp_y = |p: egui::Pos2, q: egui::Pos2, y: f32| {
                let s = (y - p.y) / (q.y - p.y);
                egui::pos2(p.x + (q.x - p.x) * s, y)
            };
            clip_edge(
                &mut poly,
                &mut scratch,
                |p| p.x >= l,
                |p, q| lerp_x(p, q, l),
            );
            if poly.is_empty() {
                continue;
            }
            clip_edge(
                &mut poly,
                &mut scratch,
                |p| p.x <= r,
                |p, q| lerp_x(p, q, r),
            );
            if poly.is_empty() {
                continue;
            }
            clip_edge(
                &mut poly,
                &mut scratch,
                |p| p.y >= t,
                |p, q| lerp_y(p, q, t),
            );
            if poly.is_empty() {
                continue;
            }
            clip_edge(
                &mut poly,
                &mut scratch,
                |p| p.y <= bm,
                |p, q| lerp_y(p, q, bm),
            );
            if poly.len() < 3 {
                continue;
            }
            let mut twice = 0.0f64;
            for i in 0..poly.len() {
                let p = poly[i];
                let q = poly[(i + 1) % poly.len()];
                twice += p.x as f64 * q.y as f64 - q.x as f64 * p.y as f64;
            }
            covered += twice.abs() / 2.0;
        }
    }
    (covered / panel_area as f64) as f32
}

/// Measure one frame of `view` drawn at `size` into a headless context.
///
/// `view` is `"overworld"`, `"overworld-far"` (the same map pulled back as far
/// as the zoom floor allows, which is where the lattice is dearest), `"yard"`,
/// `"comb"` or `"forage"`.
///
/// `app` arrives already in whatever state the view is to be measured in —
/// which day it is, which hive is open, which tile the forage scene is of —
/// because that state belongs to the caller's question, not to the drawing.
/// Several frames are run and the last is the one measured: egui settles fonts
/// and panel widths over its first couple of frames, and the forage scene's
/// flight animation only has bees in the air once its clock has run on a
/// little.
///
/// `warm` says which of the two numbers that matter is wanted. Warm is the
/// steady state: the caches hold the frame already and the measurement is what
/// a player sitting still is paying. Cold empties them immediately before the
/// measured frame — after the same warm-up, so fonts and panel widths are
/// settled either way — and measures the rebuild, which is what is paid on the
/// frame something changes.
#[cfg(test)]
pub(crate) fn geometry(app: App, view: &str, size: egui::Vec2, frames: usize) -> Geometry {
    geometry_at(app, view, size, frames, true)
}

/// How many times the view's geometry caches have built, across all three of
/// them. Only one is ever in play in a given view, so a sum is as good as a
/// breakdown and does not need the caller to know which view uses which.
#[cfg(test)]
fn cache_builds(ctx: &egui::Context) -> usize {
    comb::cache_builds(ctx) + world::cache_builds(ctx) + forage::cache_builds(ctx)
}

/// [`geometry`], with the choice of a cold or a warm measured frame.
#[cfg(test)]
pub(crate) fn geometry_at(
    app: App,
    view: &str,
    size: egui::Vec2,
    frames: usize,
    warm: bool,
) -> Geometry {
    geometry_drawn(app, view, size, frames, warm, true)
}

/// [`geometry_at`], with the `bee_sprites` setting under the caller's hand, so
/// that the diagnostic can measure the same frame both ways.
#[cfg(test)]
pub(crate) fn geometry_drawn(
    app: App,
    view: &str,
    size: egui::Vec2,
    frames: usize,
    warm: bool,
    sprites: bool,
) -> Geometry {
    fn leaves(shape: &egui::Shape, out: &mut usize) {
        match shape {
            egui::Shape::Vec(v) => {
                for s in v {
                    leaves(s, out);
                }
            }
            _ => *out += 1,
        }
    }

    let mut gui = GuiApp::with_app(app);
    gui.settings.bee_sprites = sprites;
    gui.view = match view {
        "yard" => GuiView::Yard,
        "comb" => GuiView::Comb,
        "forage" => GuiView::Forage,
        _ => GuiView::Overworld,
    };
    let far = view == "overworld-far";
    // The status panel is a chunk of a small window and nothing to do with the
    // view being measured; fold it away so the figures are the view's own.
    gui.status_open = false;
    let ctx = egui::Context::default();
    let mut out = Geometry::default();
    for f in 0..frames.max(1) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            // A wall clock for the animations that run off one. A sixtieth of a
            // second a frame is what a browser tab would be giving them.
            time: Some(f as f64 / 60.0),
            ..Default::default()
        };
        bee::drawn_reset();
        crate::sim::hive::interior_anim::scans::reset();
        // The zoom floor is only known once a frame has been drawn and the
        // window measured, so the pull-back happens from the second frame on.
        if far {
            gui.world_size = gui.min_zoom;
        }
        let measured = f + 1 == frames.max(1);
        if measured && !warm {
            comb::forget_cache(&ctx);
            world::forget_cache(&ctx);
            forage::forget_cache(&ctx);
        }
        let before = cache_builds(&ctx);
        let start = std::time::Instant::now();
        let frame = ctx.run_ui(input, |ui| {
            let _ = gui.draw(ui);
        });
        out.build_ms = start.elapsed().as_secs_f32() * 1000.0;
        out.builds = cache_builds(&ctx) - before;
        out.bees = bee::drawn_count();
        out.bee_vertices = bee::drawn_vertices();
        out.tiers = bee::drawn_tiers();
        let (frame_scans, scanned_cells, work_spot_reads) =
            crate::sim::hive::interior_anim::scans::counts();
        out.frame_scans = frame_scans;
        out.scanned_cells = scanned_cells;
        out.work_spot_reads = work_spot_reads;
        let ppp = frame.pixels_per_point;
        let shapes = frame.shapes;
        let start = std::time::Instant::now();
        let prims = ctx.tessellate(shapes.clone(), ppp);
        out.tess_ms = start.elapsed().as_secs_f32() * 1000.0;
        out.shapes = 0;
        for cs in &shapes {
            leaves(&cs.shape, &mut out.shapes);
        }
        // Text and anything else that only becomes geometry in the tessellator
        // is counted there, so the vertex figure is what the GPU is really
        // handed rather than what the drawing happened to name.
        out.vertices = prims
            .iter()
            .map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                egui::epaint::Primitive::Callback(_) => 0,
            })
            .sum();
        // Tessellated vertices and clip rects are both in points, which is
        // what `size` is given in, so no scaling by `ppp` belongs here.
        out.overdraw = overdraw(&prims, egui::Rect::from_min_size(egui::Pos2::ZERO, size));
    }
    out
}

/// What one bee costs at each rung of the detail ladder: the tier's name, the
/// on-screen radius measured at, and the vertices she tessellates to. The
/// per-bee budget the views are spending, for `gui_geometry_report`.
#[cfg(test)]
pub(crate) fn bee_tier_costs(sprites: bool) -> Vec<(String, f32, usize)> {
    let ctx = egui::Context::default();
    bee::set_sprites(&ctx, sprites);
    let mut out = Vec::new();
    // 14.6 is the comb's own bee on a 1600-wide window, which is the figure
    // the budget is argued over.
    for r in [3.0f32, 7.0, 14.6, 15.0, 40.0] {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(400.0, 300.0),
            )),
            ..Default::default()
        };
        let frame = ctx.run_ui(input, |ui| {
            let lit = |c: egui::Color32, _: f32| c;
            bee::draw(
                ui.painter(),
                egui::pos2(200.0, 150.0),
                bee::scale_for(r),
                &bee::Bee {
                    lit: &lit,
                    light: 0.8,
                    key_side: 0.0,
                    pose: bee::Pose::Top { heading: 0.0 },
                    beat: 0.0,
                    pollen: 1.0,
                    pollen_color: bee::POLLEN_UNKNOWN,
                    wing: 0.0,
                    walk: 1.0,
                    gait: 0.0,
                    tongue: 0.0,
                    coat: bee::Coat::WORKER,
                    caste: bee::Caste::Worker,
                },
            );
        });
        // Everything egui itself drew (the panel background) comes first; the
        // bee is what the closure added on top, so measure the frame against an
        // empty one of the same size.
        let empty = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(400.0, 300.0),
                )),
                ..Default::default()
            },
            |_| {},
        );
        let count = |shapes: Vec<egui::epaint::ClippedShape>| -> usize {
            ctx.tessellate(shapes, 1.0)
                .iter()
                .map(|p| match &p.primitive {
                    egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                    egui::epaint::Primitive::Callback(_) => 0,
                })
                .sum()
        };
        let verts = count(frame.shapes).saturating_sub(count(empty.shapes));
        out.push((format!("{:?}", bee::lod_for(r)), r, verts));
    }
    out
}

/// What a crowd of `n` bees of radius `r` costs: vertices, milliseconds to
/// build the mesh, milliseconds to tessellate it.
///
/// The review's figure for the old drawing was five hundred bees at about 292k
/// vertices and 7 ms, so this measures the same crowd rather than arguing from
/// a per-bee figure.
#[cfg(test)]
pub(crate) fn bee_crowd_cost(n: usize, r: f32, sprites: bool) -> (String, usize, f32, f32) {
    let lit = |c: egui::Color32, _: f32| c;
    let bee = bee::Bee {
        lit: &lit,
        light: 0.8,
        key_side: 0.0,
        pose: bee::Pose::Top { heading: 0.7 },
        beat: 0.0,
        pollen: 1.0,
        pollen_color: bee::POLLEN_UNKNOWN,
        wing: 1.0,
        walk: 1.0,
        gait: 0.0,
        tongue: 0.0,
        coat: bee::Coat::WORKER,
        caste: bee::Caste::Worker,
    };
    let ctx = egui::Context::default();
    bee::set_sprites(&ctx, sprites);
    // The tessellator wants fonts loaded even for a mesh that has no text in
    // it, and they only arrive on the first pass through the context. Baking
    // the sheet also wants a context that has been through a frame, and both
    // happen here so that neither lands inside the timed stretch below.
    let _ = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(400.0, 300.0),
            )),
            ..Default::default()
        },
        |_| {},
    );
    let empty = bee::crowd(&ctx);
    let start = std::time::Instant::now();
    let mut mesh = empty.clone();
    for i in 0..n {
        let x = 20.0 + (i % 40) as f32 * 2.5 * r;
        let y = 20.0 + (i / 40) as f32 * 2.5 * r;
        bee::add(&mut mesh, egui::pos2(x, y), bee::scale_for(r), &bee);
    }
    let build_ms = start.elapsed().as_secs_f32() * 1000.0;
    let verts = mesh.vertices.len();
    let shapes = vec![egui::epaint::ClippedShape {
        clip_rect: egui::Rect::EVERYTHING,
        shape: egui::Shape::mesh(mesh),
    }];
    let start = std::time::Instant::now();
    let _ = ctx.tessellate(shapes, 1.0);
    let tess_ms = start.elapsed().as_secs_f32() * 1000.0;
    (format!("{:?}", bee::lod_for(r)), verts, build_ms, tess_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seating the camera on a tile actually frames *that* tile.
    ///
    /// The camera lives in continuous hex world space, so the only honest check
    /// is to ask the simulation which tile the camera is standing on and get
    /// the one we asked for back. The square-grid `(x + 0.5, y + 0.5)` this
    /// replaced drifts east with the column — it lands on the right tile only
    /// near the first column — so a new game opened well off to the side of the
    /// player's first hive.
    #[test]
    fn the_camera_frames_the_tile_it_is_seated_on() {
        for &(x, y) in &[(0, 0), (1, 1), (2, 7), (37, 12), (100, 60), (255, 199)] {
            let cam = cam_on(x, y);
            assert_eq!(
                sim_hex::hex_at(crate::geometry::Vec2::new(cam.x, cam.y)),
                (x, y),
                "camera seated on {x},{y} frames another tile"
            );
        }
    }

    /// The quantity buttons never promise more than the wallet can pay for, and
    /// rows that sell rather than buy always act exactly once.
    #[test]
    fn shop_quantities_respect_the_wallet() {
        assert_eq!(ShopQty::One.count(Some(10), 1000), 1);
        assert_eq!(ShopQty::Five.count(Some(10), 1000), 5);
        assert_eq!(ShopQty::Ten.count(Some(10), 1000), 10);
        assert_eq!(ShopQty::Max.count(Some(10), 1000), 100);
        // A thin wallet trims every setting down to what it can afford.
        assert_eq!(ShopQty::Ten.count(Some(10), 25), 2);
        assert_eq!(ShopQty::Max.count(Some(10), 5), 0);
        // Selling rows have no unit cost and are done once.
        assert_eq!(ShopQty::Max.count(None, 1000), 1);
    }

    /// A small procedural game with two hives in its yard, wrapped in the
    /// graphical shell. Built by hand rather than through [`GuiApp::new`] so
    /// the tests don't pay for generating Tasmania.
    fn gui_with_two_hives() -> GuiApp {
        let mut app = App::with_seed_map(7, crate::sim::MapKind::Procedural { w: 60, h: 40 });
        app.running = true;
        let pos = app.apiaries[0].pos;
        let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::seed_from_u64(7);
        let hive = crate::sim::Hive::new(pos, app.clock.tick, &mut rng);
        app.apiaries[0].hives.push(hive);
        app.sel_apiary = 0;
        app.sel_hive = 0;
        app.cursor = pos;
        GuiApp::with_app(app)
    }

    /// Leave a hive's interior animation looking like a colony that was last
    /// watched a long time ago: a crowd on the comb and a stale snapshot.
    fn make_stale(gui: &mut GuiApp, ai: usize, hi: usize) {
        let hive = &mut gui.app.apiaries[ai].hives[hi];
        hive.queen_anim.ready = true;
        hive.hall_bees.push(crate::sim::hive::HallBee::new(
            0,
            (1.0, 1.0),
            (2.0, 2.0),
            0,
            crate::sim::hive::HallJob::Resident,
        ));
    }

    fn is_stale(gui: &GuiApp, ai: usize, hi: usize) -> bool {
        let hive = &gui.app.apiaries[ai].hives[hi];
        !hive.hall_bees.is_empty() || hive.queen_anim.ready
    }

    /// Press a key at the shell, headlessly.
    fn press(gui: &mut GuiApp, key: Key) {
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let _ = ctx.run_ui(raw, |ui| gui.handle_input(ui.ctx()));
    }

    /// `k` raises and drops the comb key, and the key draws.
    ///
    /// The palette can only carry so much: several classes of cell are
    /// genuinely close in colour, and the player has to have somewhere to go
    /// and read what they mean. A key that cannot be opened from the keyboard
    /// is one more thing to hunt for with the mouse, so it gets a binding
    /// beside the log's.
    #[test]
    fn k_opens_and_closes_the_comb_key() {
        let mut gui = gui_with_two_hives();
        assert!(!gui.legend_open);
        press(&mut gui, Key::K);
        assert!(gui.legend_open, "`k` must raise the comb key");
        press(&mut gui, Key::K);
        assert!(!gui.legend_open, "`k` again must drop it");

        // And it renders: every class gets a row, so the window has at least as
        // many labels as the palette has classes.
        gui.legend_open = true;
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            gui.legend_window(ui.ctx());
        });
        assert!(gui.legend_open, "drawing the key must not close it");
    }

    /// The move window books what is ticked, forgets the ticks when another
    /// apiary is selected, and draws a move at every stage.
    #[test]
    fn the_move_window_books_the_ticked_hives() {
        use crate::sim::migration::{Stage, Vehicle};
        let mut gui = gui_with_two_hives();
        let mut far = crate::sim::Apiary::with_hive(gui.app.apiaries[0].hives[0].clone());
        far.pos.0 += 20;
        far.hives.push(far.hives[0].clone());
        gui.app.apiaries.push(far);
        gui.app.vehicles.push(Vehicle::Truck);
        gui.app.wallet = 10_000;
        gui.moves_open = true;
        let draw = |gui: &mut GuiApp| {
            let ctx = egui::Context::default();
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                gui.moves_window(ui.ctx());
            });
        };
        draw(&mut gui);
        assert_eq!(gui.move_pick, (0, vec![false, false]));
        gui.move_pick.1[1] = true;
        gui.move_to = Some(1);
        draw(&mut gui);
        assert!(gui.moves_open, "drawing must not close it");
        assert_eq!(
            gui.move_pick.1,
            vec![false, true],
            "redrawing keeps the ticks"
        );
        gui.app.book_move(0, &[1], 0, 1).unwrap();
        draw(&mut gui);
        gui.app.sel_apiary = 1;
        draw(&mut gui);
        assert_eq!(
            gui.move_pick,
            (1, vec![false, false]),
            "ticks belong to one yard"
        );
        let cargo = vec![gui.app.apiaries[0].hives.remove(1)];
        gui.app.moves[0].stage = Stage::OnRoad {
            left: gui.app.clock.tick,
            arrive: gui.app.clock.tick + 100,
            cargo,
        };
        draw(&mut gui);
    }

    #[test]
    fn the_wild_window_lists_what_is_known_and_the_jobs_booked() {
        use crate::sim::wild::JobKind;
        let mut gui = gui_with_two_hives();
        let home = gui.app.apiaries[0].pos;
        let now = gui.app.clock.tick;
        let id = gui.app.wild.hang(
            (home.0 + 3, home.1),
            800.0,
            crate::sim::Queen::default(),
            now,
            true,
        );
        gui.app.wild.look(now, |_| true);
        gui.app.wallet = 10_000;
        assert!(gui.app.book_job(JobKind::Explore(home)));
        gui.wild_open = true;
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            gui.wild_window(ui.ctx());
        });
        assert!(gui.wild_open, "drawing must not close it");
        assert!(
            gui.app.job_precheck(JobKind::Catch(id)).is_err(),
            "no spare hive: the Catch button is greyed with the reason"
        );
    }

    /// The map's tile menu outlives the click that opened it, closes on a
    /// click elsewhere or Escape, goes when the map does, and books the trip
    /// or opens the scene the player picks from it.
    #[test]
    fn the_tile_menu_books_looks_and_closes_when_it_should() {
        let mut gui = gui_with_two_hives();
        gui.view = GuiView::Overworld;
        let menu = tile_menu::TileMenu {
            tile: gui.app.apiaries[0].pos,
            at: egui::pos2(300.0, 300.0),
            fresh: true,
        };
        let ctx = egui::Context::default();
        let click = |at: egui::Pos2| {
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            vec![egui::Event::PointerMoved(at), button(true), button(false)]
        };
        let frame = |gui: &mut GuiApp, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(800.0, 600.0),
                )),
                events,
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| gui.tile_menu_window(ui.ctx()));
        };
        let away = egui::pos2(20.0, 20.0);

        gui.tile_menu = Some(menu);
        frame(&mut gui, click(away));
        assert!(gui.tile_menu.is_some(), "the opening click closed it");
        frame(&mut gui, vec![]);
        assert!(gui.tile_menu.is_some(), "an idle frame closed it");
        frame(&mut gui, click(away));
        assert!(gui.tile_menu.is_none(), "a click elsewhere left it open");

        gui.tile_menu = Some(menu);
        frame(&mut gui, vec![]);
        frame(
            &mut gui,
            vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(gui.tile_menu.is_none(), "Escape left it open");

        gui.tile_menu = Some(menu);
        gui.view = GuiView::Yard;
        frame(&mut gui, vec![]);
        assert!(gui.tile_menu.is_none(), "it outlived the map");

        // Booking from it books the trip; looking opens the tile's scene.
        use crate::sim::wild::JobKind;
        gui.view = GuiView::Overworld;
        gui.app.wallet = 10_000;
        let kind = JobKind::Explore(menu.tile);
        gui.on_tile_menu(menu, Some(tile_menu::MenuAction::Book(kind)));
        assert!(
            gui.app.workforce.keepers[0].queue.iter().any(|j|
                matches!(j.work, crate::app::keepers::Work::Wild { kind: queued, .. } if queued == kind)),
            "nothing booked"
        );
        assert!(gui.tile_menu.is_none());
        gui.on_tile_menu(menu, Some(tile_menu::MenuAction::Look));
        assert_eq!(gui.view, GuiView::Forage);
        assert_eq!(gui.app.resource_tile, Some(menu.tile));
    }

    /// The flow calendar is built once per world and redrawn from the cache,
    /// and a new world gets a calendar of its own.
    #[test]
    fn the_flow_calendar_is_built_once_per_world() {
        let mut gui = gui_with_two_hives();
        gui.calendar_open = true;
        let draw = |gui: &mut GuiApp| {
            let ctx = egui::Context::default();
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                gui.calendar_window(ui.ctx());
            });
        };
        draw(&mut gui);
        let key = gui.calendar.as_ref().map(|(k, _)| *k);
        assert!(key.is_some(), "opening the calendar builds it");
        assert!(gui.calendar_open, "drawing must not close it");
        draw(&mut gui);
        assert_eq!(gui.calendar.as_ref().map(|(k, _)| *k), key);
        gui.app.worldgen_count += 1;
        draw(&mut gui);
        assert_ne!(
            gui.calendar.as_ref().map(|(k, _)| *k),
            key,
            "a new world needs a new calendar"
        );
    }

    /// A window that already owns the keyboard keeps `k` to itself, exactly as
    /// it keeps `l` — otherwise the key opens behind the shop.
    #[test]
    fn the_comb_key_does_not_open_behind_a_modal() {
        let mut gui = gui_with_two_hives();
        gui.shop_open = true;
        press(&mut gui, Key::K);
        assert!(!gui.legend_open);
    }

    /// Every way into a hive's interior starts its animation afresh.
    ///
    /// The interior view is a snapshot diff taken while the hive is open, so a
    /// colony re-opened after a season away is judged against a season-old
    /// snapshot: the brood laid while you were gone shows as empty comb until
    /// the queen has walked the frame laying it all over again. The terminal
    /// front-end has always reset on entry; this is the graphical one's
    /// equivalent, and it has to hold for *every* door into the view.
    #[test]
    fn every_way_into_a_hive_starts_its_interior_afresh() {
        // `v`, drilling in from the overworld.
        let mut gui = gui_with_two_hives();
        make_stale(&mut gui, 0, 0);
        press(&mut gui, Key::V);
        assert!(matches!(gui.view, GuiView::Comb));
        assert!(!is_stale(&gui, 0, 0), "`v` into the comb must reset it");

        // `s` in the yard.
        let mut gui = gui_with_two_hives();
        gui.view = GuiView::Yard;
        make_stale(&mut gui, 0, 0);
        press(&mut gui, Key::S);
        assert!(matches!(gui.view, GuiView::Comb));
        assert!(!is_stale(&gui, 0, 0), "`s` in the yard must reset it");

        // A click on a hive in the yard, and the operation dashboard's Open.
        let mut gui = gui_with_two_hives();
        make_stale(&mut gui, 0, 0);
        gui.enter_hive(0, 0, GuiView::Comb);
        assert!(!is_stale(&gui, 0, 0));

        let mut gui = gui_with_two_hives();
        make_stale(&mut gui, 0, 0);
        gui.open_colony(0);
        assert!(matches!(gui.view, GuiView::Comb));
        assert!(!is_stale(&gui, 0, 0), "the dashboard must reset it");

        // Setting up a split, which draws the parent's comb.
        let mut gui = gui_with_two_hives();
        make_stale(&mut gui, 0, 0);
        gui.apply_panel(false, false, true, None);
        assert!(matches!(gui.view, GuiView::Split));
        assert!(!is_stale(&gui, 0, 0), "the split view must reset it");
    }

    /// Reaching into another colony's stack on the bench is opening a different
    /// hive, so that one's interior starts afresh — while clicking about within
    /// the hive already in view leaves its crowd alone.
    #[test]
    fn switching_colony_reopens_the_hive_but_staying_put_does_not() {
        let mut gui = gui_with_two_hives();
        gui.view = GuiView::Bench;
        make_stale(&mut gui, 0, 0);
        make_stale(&mut gui, 0, 1);

        gui.apply_stack_event(Some(stack::StackEvent::Select(crate::app::FrameRef {
            hive: 0,
            frame: 2,
        })));
        assert_eq!(gui.app.sel_hive, 0);
        assert!(
            is_stale(&gui, 0, 0),
            "clicking a frame of the hive already in view must not restart it"
        );

        gui.apply_stack_event(Some(stack::StackEvent::Select(crate::app::FrameRef {
            hive: 1,
            frame: 1,
        })));
        assert_eq!(gui.app.sel_hive, 1);
        assert!(!is_stale(&gui, 0, 1), "the newly-opened hive is reset");

        // And the arrow keys, which walk the bench preview along the yard.
        let mut gui = gui_with_two_hives();
        gui.view = GuiView::Bench;
        make_stale(&mut gui, 0, 1);
        press(&mut gui, Key::ArrowRight);
        assert_eq!(gui.app.sel_hive, 1);
        assert!(!is_stale(&gui, 0, 1), "stepping onto a hive resets it");
    }

    /// Every shop row lands under a heading, and the rows arrive already
    /// grouped, so no heading is ever printed twice.
    #[test]
    fn shop_sections_group_the_list() {
        let rows = App::new().shop_rows();
        let mut seen: Vec<&'static str> = Vec::new();
        let mut last: Option<&'static str> = None;
        for row in rows {
            let s = shop_section(row);
            if last != Some(s) {
                assert!(!seen.contains(&s), "section {s} is split up");
                seen.push(s);
                last = Some(s);
            }
        }
        assert!(seen.len() >= 3, "the list is broken into sections");
    }

    /// A small procedural world: the Tasmania map costs seconds to build and
    /// none of these tests care what the land looks like.
    fn test_gui() -> GuiApp {
        GuiApp::with_app(App::with_seed_map(
            1,
            crate::sim::world::MapKind::Procedural { w: 60, h: 40 },
        ))
    }

    fn key_press(key: Key) -> egui::RawInput {
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        input
    }

    /// Run one headless frame, optionally drawing a button and parking the
    /// keyboard focus on it first, so `handle_input` sees exactly what it would
    /// see with a side-panel button focused.
    fn frame(gui: &mut GuiApp, ctx: &egui::Context, input: egui::RawInput, focus: bool) {
        let _ = ctx.run_ui(input, |ui| {
            let r = ui.button("a button");
            if focus {
                ui.memory_mut(|m| m.request_focus(r.id));
            } else {
                // Focus survives from frame to frame, so a frame that means
                // "nothing is focused" has to say so.
                ui.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
            }
            gui.handle_input(ui.ctx());
        });
    }

    /// Tab belongs to egui, which uses it to walk keyboard focus. It used to
    /// switch view as well, which left focus sitting on a side-panel button
    /// where the next Space or Enter "clicked" it — opening the shop, or worse,
    /// loading a save over the running game.
    #[test]
    fn tab_does_not_switch_the_view() {
        let ctx = egui::Context::default();
        let mut gui = test_gui();
        for _ in 0..6 {
            frame(&mut gui, &ctx, key_press(Key::Tab), false);
            assert_eq!(gui.view, GuiView::Overworld, "Tab moved the view");
        }
    }

    /// `V` took Tab's place in the drill-in/out cycle.
    #[test]
    fn v_cycles_between_the_map_and_the_comb() {
        let ctx = egui::Context::default();
        let mut gui = test_gui();
        frame(&mut gui, &ctx, key_press(Key::V), false);
        assert_eq!(gui.view, GuiView::Comb);
        frame(&mut gui, &ctx, key_press(Key::V), false);
        assert_eq!(gui.view, GuiView::Overworld);
    }

    /// Arrows are a focused widget's too: egui's `Slider` and `DragValue` drag
    /// on them, and this game has colony-settings sliders — so an arrow press
    /// must not also walk the map cursor underneath them.
    #[test]
    fn arrows_with_a_focused_widget_do_not_move_the_cursor() {
        let ctx = egui::Context::default();
        let mut gui = test_gui();
        let before = gui.app.cursor;
        frame(&mut gui, &ctx, key_press(Key::ArrowRight), true);
        assert_eq!(gui.app.cursor, before, "an arrow leaked past the slider");
        // With nothing focused the map takes it again.
        frame(&mut gui, &ctx, key_press(Key::ArrowRight), false);
        assert_eq!(gui.app.cursor, (before.0 + 1, before.1));
    }

    /// With a widget focused, Space is the widget's (egui clicks it); the game
    /// must not also take it as pause.
    #[test]
    fn space_with_a_focused_widget_does_not_pause() {
        let ctx = egui::Context::default();
        let mut gui = test_gui();
        let before = gui.app.speed;
        frame(&mut gui, &ctx, key_press(Key::Space), true);
        assert_eq!(
            gui.app.speed, before,
            "Space leaked past the focused widget"
        );
    }

    /// With nothing focused it is a game key again.
    #[test]
    fn space_without_focus_pauses() {
        let ctx = egui::Context::default();
        let mut gui = test_gui();
        frame(&mut gui, &ctx, key_press(Key::Space), false);
        assert_eq!(gui.app.speed, Speed::Paused);
        frame(&mut gui, &ctx, key_press(Key::Space), false);
        assert_ne!(gui.app.speed, Speed::Paused);
    }

    /// Escape with a widget focused only gives the focus back. It must not also
    /// open the game menu, or a stray Tab would hide the map behind the menu.
    #[test]
    fn escape_with_focus_only_clears_the_focus() {
        let ctx = egui::Context::default();
        let mut gui = test_gui();
        frame(&mut gui, &ctx, key_press(Key::Escape), true);
        assert!(
            !gui.menu.open,
            "Escape opened the menu past a focused widget"
        );
        assert!(
            ctx.memory(|m| m.focused().is_none()),
            "Escape left the focus where it was"
        );
        // And with the focus gone it reaches the game again.
        frame(&mut gui, &ctx, key_press(Key::Escape), false);
        assert!(gui.menu.open, "Escape no longer opens the menu");
    }

    /// How long the app asked to wait before the next frame.
    fn repaint_delay(gui: &GuiApp, ctx: &egui::Context) -> Duration {
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            gui.schedule_repaint(ui.ctx());
        });
        out.viewport_output
            .values()
            .map(|v| v.repaint_delay)
            .min()
            .unwrap_or(Duration::MAX)
    }

    /// A paused comb is a still picture, so the app must stop asking for frames
    /// at the display's refresh rate; a running sim still interpolates motion
    /// every frame.
    #[test]
    fn a_paused_still_view_stops_asking_for_frames() {
        let ctx = egui::Context::default();
        let mut gui = test_gui();
        gui.view = GuiView::Comb;
        gui.app.speed = Speed::Paused;
        // egui itself asks for an immediate repaint over its first frames
        // (fonts, layout); settle before measuring.
        for _ in 0..4 {
            repaint_delay(&gui, &ctx);
        }
        assert!(
            repaint_delay(&gui, &ctx) > Duration::ZERO,
            "paused comb still repaints continuously"
        );
        gui.app.speed = Speed::X1;
        assert_eq!(
            repaint_delay(&gui, &ctx),
            Duration::ZERO,
            "a running sim must repaint every frame"
        );
    }

    /// Every string the GUI lays out while drawing a panel, so a test can read
    /// what the player would read.
    fn laid_out_text(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.job.text.clone()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for cs in shapes {
            walk(&cs.shape, &mut out);
        }
        out
    }

    /// Draw `panel` twice (the first pass lays windows out, the second draws
    /// them at that size) and return every string it put on screen.
    fn drawn_text(
        gui: &mut GuiApp,
        mut panel: impl FnMut(&mut GuiApp, &mut egui::Ui),
    ) -> Vec<String> {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1600.0, 900.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run_ui(input.clone(), |ui| panel(gui, ui));
        let out = ctx.run_ui(input, |ui| panel(gui, ui));
        laid_out_text(&out.shapes)
    }

    #[test]
    fn bench_and_yard_captions_use_the_same_real_bee_count() {
        let mut gui = test_gui();
        let bees = units::bee_count(gui.app.current_hive().population() as f32);
        for view in [GuiView::Bench, GuiView::Yard] {
            gui.view = view;
            let texts = drawn_text(&mut gui, |g, ui| {
                g.draw(ui);
            });
            let caption = texts
                .iter()
                .find(|s| {
                    if view == GuiView::Bench {
                        s.starts_with("▸ Hive 1 ·") || s.starts_with("Hive 1 ·")
                    } else {
                        s.starts_with("Apiary yard")
                    }
                })
                .expect("colony caption");
            assert!(caption.contains(&format!("{bees} bees")), "{caption}");
        }
    }

    #[test]
    fn thermal_records_display_only_collected_site_and_age_not_unseen_current_temperature() {
        use crate::sim::observation::Probe;
        let mut gui = test_gui();
        let tick = gui.app.clock.tick;
        let h = gui.app.current_hive_mut();
        for frame in &mut h.frames {
            frame.cells.fill(crate::sim::interior::Cell::Comb);
        }
        h.recount();
        h.hive_temp = 7.0;
        h.obs.probes = vec![Some(Probe::default()); h.boxes()];
        h.collect_instruments(tick, true);
        h.hive_temp = 91.0;
        h.brood_temp = 92.0;
        gui.app.clock.tick += 2 * TICKS_PER_DAY;
        let texts = drawn_text(&mut gui, |g, ui| g.records_ui(ui));
        let probe = texts.iter().find(|s| s.starts_with("Box 1 probe")).unwrap();
        assert!(
            probe.contains("~7 ±2 °C (box air; no brood in this box)"),
            "{probe}"
        );
        assert!(probe.contains("2.0d old; stale"), "{probe}");
        assert!(!probe.contains("91") && !probe.contains("92"));
        assert!(
            gui.app
                .current_hive()
                .obs
                .thermal_concerns(gui.app.clock.tick)
                .is_empty()
        );
    }

    #[test]
    fn records_show_real_bee_counts_and_only_observed_queen_changes() {
        use crate::sim::observation::{InspectionRecord, QuickReading};
        use crate::sim::{Queen, QueenGrade};

        let mut gui = test_gui();
        gui.app.workforce.record_keeping = true;
        gui.app.clock.tick = 3 * TICKS_PER_DAY;
        let h = &mut gui.app.apiaries[0].hives[0];
        h.obs.marked_queen = Some(h.queen.id);
        h.obs.history = (0..3)
            .map(|day| InspectionRecord {
                reading: QuickReading {
                    tick: day * TICKS_PER_DAY,
                    population: 800.0,
                    food: 100.0,
                },
                brood: Some(50.0),
                queen: Some(h.queen),
                thermal: None,
            })
            .collect();
        let before = drawn_text(&mut gui, |g, ui| g.records_ui(ui));
        assert!(before.iter().any(|s| s.contains("8,000 bees")));
        assert!(
            before
                .iter()
                .any(|s| s == "Last seen queen: marked; observed 1.0 days ago")
        );
        assert!(
            before
                .iter()
                .any(|s| s.starts_with("Recorded queen: gentleness"))
        );
        let replacement = Queen::bought(QueenGrade::Select, 77, gui.app.clock.tick);
        gui.app.apiaries[0].hives[0].requeen(replacement);
        assert_eq!(drawn_text(&mut gui, |g, ui| g.records_ui(ui)), before);
        gui.app.apiaries[0].hives[0]
            .obs
            .observe_queen(gui.app.clock.tick, replacement);
        let after = drawn_text(&mut gui, |g, ui| g.records_ui(ui));
        assert!(
            after
                .iter()
                .any(|s| s == "Last seen queen: unmarked; observed 0.0 days ago")
        );
        assert!(
            !after
                .iter()
                .any(|s| s.starts_with("Recorded queen: gentleness"))
        );
    }

    #[test]
    fn gui_business_policy_survives_new_games_and_loads() {
        let mut gui = test_gui();
        let bytes = gui.app.encode_save().unwrap();
        assert!(gui.app.business_systems_enabled);
        gui.app
            .start_new_game(2, crate::sim::MapKind::Procedural { w: 32, h: 32 });
        assert!(gui.app.business_systems_enabled);
        gui.app.apply_snapshot(App::decode_save(&bytes).unwrap());
        assert!(gui.app.business_systems_enabled);
    }

    /// G4: nothing the player reads may be in the simulation's abstract store
    /// units. The old readouts said "1480 u", which told a beekeeper nothing
    /// and hid whether the simulation was realistic; they now say "1.2 kg".
    ///
    /// This walks the text the status panel, the shop and the dashboard
    /// actually lay out, rather than the source, so a new readout added later
    /// in abstract units fails here too.
    #[test]
    fn no_panel_shows_abstract_store_units() {
        for view in [GuiView::Yard, GuiView::Comb, GuiView::Operation] {
            let mut gui = test_gui();
            gui.view = view;
            // Enough of everything on hand that the mass readouts are exercised
            // rather than all reading "0 g".
            gui.app.apiaries[0].stores.honey = 6_000;
            gui.app.apiaries[0].stores.jars = 10;
            let mut text = drawn_text(&mut gui, |g, ui| g.status_panel(ui));
            if view == GuiView::Operation {
                text.extend(drawn_text(&mut gui, |g, ui| {
                    operation::draw(ui, &g.app);
                }));
            }
            gui.shop_open = true;
            text.extend(drawn_text(&mut gui, |g, ui| g.shop_window(ui.ctx())));

            assert!(!text.is_empty(), "{view:?} drew nothing");
            for line in &text {
                for part in line.split(['\n', '\u{00b7}']) {
                    let part = part.trim();
                    assert!(
                        !part.ends_with(" u"),
                        "{view:?} still shows abstract units: {line:?}"
                    );
                }
            }
            assert!(
                text.iter().any(|t| t.contains("kg") || t.contains(" g")),
                "{view:?} shows no mass at all: {text:?}"
            );
        }
    }

    /// Each view tells the simulation which yards are on screen, so those run
    /// in full and the rest in the fast tier (ROADMAP §3): the map watches the
    /// yards it shows close up, the yard and bench their own, the forage scene
    /// those in flying range of its tile, and the hive and dashboard none.
    #[test]
    fn each_view_says_which_yards_it_shows() {
        let watched = |gui: &mut GuiApp| {
            gui.drive();
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(1600.0, 900.0),
                )),
                ..Default::default()
            };
            let _ = ctx.run_ui(input, |ui| {
                let _ = gui.draw(ui);
            });
            gui.app.watched.clone().expect("the GUI always says")
        };
        // Big enough to zoom out past single tiles and to pan away from home.
        let mut gui = GuiApp::with_app(App::with_seed_map(
            1,
            crate::sim::world::MapKind::Procedural { w: 400, h: 300 },
        ));
        let home = gui.app.apiaries[0].pos;

        gui.view = GuiView::Overworld;
        gui.cam = cam_on(home.0, home.1);
        gui.world_size = 30.0;
        assert_eq!(watched(&mut gui), vec![0], "zoomed in on the yard");
        let away = if home.0 < 200 {
            home.0 + 150
        } else {
            home.0 - 150
        };
        gui.cam = cam_on(away, home.1);
        assert_eq!(watched(&mut gui), Vec::<usize>::new(), "panned away");
        gui.cam = cam_on(home.0, home.1);
        gui.world_size = gui.min_zoom;
        assert_eq!(watched(&mut gui), Vec::<usize>::new(), "zoomed right out");

        gui.view = GuiView::Yard;
        assert_eq!(watched(&mut gui), vec![0]);
        gui.view = GuiView::Comb;
        assert_eq!(watched(&mut gui), Vec::<usize>::new());

        gui.view = GuiView::Forage;
        gui.app.resource_tile = Some(home);
        assert_eq!(watched(&mut gui), vec![0], "foraging at home");
        let far = (away, home.1);
        gui.app.resource_tile = Some(far);
        assert_eq!(
            watched(&mut gui),
            Vec::<usize>::new(),
            "out of flying range"
        );
    }

    /// The hive readout has to speak the beekeeper's units: a mass of honey, a
    /// count of real bees and frames of bees and brood.
    #[test]
    fn the_hive_readout_is_in_beekeepers_units() {
        let mut gui = test_gui();
        gui.view = GuiView::Yard;
        let text = drawn_text(&mut gui, |g, ui| g.status_panel(ui)).join("\n");
        for want in ["bees", "frame", "kg"] {
            assert!(
                text.contains(want),
                "no {want:?} in the hive readout: {text}"
            );
        }
    }

    /// A toast that fades while the sim is paused still gets the frame that
    /// takes it off the screen.
    #[test]
    fn a_toast_still_schedules_the_frame_that_clears_it() {
        let mut gui = test_gui();
        gui.app.speed = Speed::Paused;
        assert_eq!(gui.app.notice_expiry(), None);
        gui.app.set_toast("hello");
        let left = gui.app.notice_expiry().expect("a toast is showing");
        assert!(left > Duration::ZERO && left <= Duration::from_secs(4));
    }

    // -----------------------------------------------------------------------
    // G5: time controls, the help overlay and inspections that don't freeze
    // the window.
    // -----------------------------------------------------------------------

    /// A screen the size of a comfortable window, for layout tests.
    fn screen(w: f32, h: f32) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h))),
            ..Default::default()
        }
    }

    /// Where a laid-out string ended up on screen, as a point inside it.
    fn text_at(shapes: &[egui::epaint::ClippedShape], want: &str) -> Option<egui::Pos2> {
        fn walk(shape: &egui::Shape, want: &str, out: &mut Option<egui::Pos2>) {
            match shape {
                egui::Shape::Text(t) if t.galley.job.text == want => {
                    *out = Some(t.pos + t.galley.rect.size() * 0.5);
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        walk(s, want, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = None;
        for cs in shapes {
            walk(&cs.shape, want, &mut out);
        }
        out
    }

    /// Click the top bar's button labelled `label` with the mouse alone: lay
    /// the bar out, find where that label landed, and press and release there.
    fn click_top_bar(gui: &mut GuiApp, label: &str) {
        let ctx = egui::Context::default();
        let out = ctx.run_ui(screen(1200.0, 800.0), |ui| gui.top_bar(ui));
        let pos = text_at(&out.shapes, label)
            .unwrap_or_else(|| panic!("the top bar has no {label:?} on it"));
        let mut input = screen(1200.0, 800.0);
        input.events = vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ];
        let _ = ctx.run_ui(input, |ui| gui.top_bar(ui));
    }

    /// The time controls work with the mouse alone: a speed button sets that
    /// speed, and ⏸ stops and restarts the clock at the speed the player had
    /// chosen rather than at 1×.
    #[test]
    fn the_speed_buttons_work_with_the_mouse() {
        let mut gui = test_gui();
        assert_eq!(gui.app.speed, Speed::X1);

        click_top_bar(&mut gui, "4\u{d7}");
        assert_eq!(gui.app.speed, Speed::X4, "clicking 4\u{d7} did nothing");

        click_top_bar(&mut gui, "\u{23f8}");
        assert_eq!(
            gui.app.speed,
            Speed::Paused,
            "\u{23f8} did not stop the clock"
        );
        click_top_bar(&mut gui, "\u{23f8}");
        assert_eq!(
            gui.app.speed,
            Speed::X4,
            "\u{23f8} twice must give back the speed that was running"
        );
    }

    /// F1 raises and drops the help, and the help carries the keys for the view
    /// that is open — the per-view hints the old left-hand panel showed.
    #[test]
    fn f1_raises_the_help_with_this_view_s_keys() {
        let ctx = egui::Context::default();
        let mut gui = test_gui();
        assert!(!gui.help_open, "the help starts out of the way");
        frame(&mut gui, &ctx, key_press(Key::F1), false);
        assert!(gui.help_open, "F1 did not raise the help");
        frame(&mut gui, &ctx, key_press(Key::F1), false);
        assert!(!gui.help_open, "F1 again did not drop it");

        // A focused widget cannot swallow it: no egui widget takes F1.
        frame(&mut gui, &ctx, key_press(Key::F1), true);
        assert!(gui.help_open, "a focused widget ate F1");

        // The dashboard's own keys are in it when the dashboard is open.
        gui.view = GuiView::Operation;
        let text = drawn_text(&mut gui, |g, ui| g.help_body(ui)).join("\n");
        assert!(
            text.contains("F1"),
            "the help does not say how it is raised"
        );
        assert!(
            text.contains("queue inspection"),
            "the dashboard's keys are missing from the help: {text}"
        );
    }

    /// The About dialog carries all four data credits, and the help window
    /// is how a player reaches it.
    ///
    /// This is the licence obligation as a test rather than as an intention.
    /// Copernicus Article 6(a) asks that the *General Public* be informed,
    /// and the General Public is the player, so a doc comment does not
    /// discharge it and a dialog they can open does.
    #[test]
    fn the_about_dialog_credits_every_data_source_the_island_is_built_from() {
        let mut gui = test_gui();
        let help = drawn_text(&mut gui, |g, ui| g.help_body(ui)).join("\n");
        assert!(
            help.contains("About & data sources"),
            "the help offers no route to the credits: {help}"
        );

        gui.about_open = true;
        let text = drawn_text(&mut gui, |g, ui| g.about_body(ui)).join("\n");
        for fragment in [
            crate::credits::COPERNICUS_CREDIT,
            crate::credits::TASVEG_CREDIT,
            crate::credits::OSM_CREDIT,
            crate::credits::NATURAL_EARTH_CREDIT,
            crate::credits::COPERNICUS_DISCLAIMER,
            crate::credits::NO_ENDORSEMENT,
        ] {
            assert!(
                text.contains(fragment),
                "the About dialog never showed {fragment:?}"
            );
        }
        // Article 6(d). The phrase everyone reaches for first is the one the
        // licence forbids.
        assert!(!text.to_lowercase().contains("powered by"));
    }

    /// The `?` button is the mouse's way to the same help.
    #[test]
    fn the_help_button_raises_the_help() {
        let mut gui = test_gui();
        click_top_bar(&mut gui, "?");
        assert!(gui.help_open, "the top bar's ? did not raise the help");
    }

    /// The point of folding the status panel away: at the 900 px minimum
    /// window width the view in the middle used to get about 430 px of it,
    /// with 220 px of key hints down one side and 248 px of panel down the
    /// other. The hints are a window now and the panel folds, so the picture
    /// gets the rest.
    #[test]
    fn the_central_view_is_wide_enough_in_a_small_window() {
        let ctx = egui::Context::default();
        let mut gui = test_gui();
        gui.status_open = false;
        // Two passes: panel sizes settle on the first.
        let mut width = 0.0;
        for _ in 0..2 {
            let _ = ctx.run_ui(screen(900.0, 600.0), |ui| width = gui.draw(ui).width());
        }
        assert!(
            width >= 600.0,
            "the central view is only {width} px wide at a 900 px window"
        );
        // Opened again it is back to an instrument panel, but never more than
        // the space it is allowed.
        gui.status_open = true;
        let mut open_width = 0.0;
        for _ in 0..2 {
            let _ = ctx.run_ui(screen(900.0, 600.0), |ui| open_width = gui.draw(ui).width());
        }
        assert!(
            open_width < width && open_width >= 900.0 - 420.0 - 2.0,
            "the open status panel takes {} px, outside its 200..420 range",
            width - open_width
        );
    }

    #[test]
    fn keeper_work_does_not_lock_navigation_or_advance_a_paused_game() {
        let ctx = egui::Context::default();
        let mut gui = gui_with_two_hives();
        gui.app.speed = Speed::Paused;
        gui.view = GuiView::Operation;
        let before = gui.app.clock.tick;
        gui.inspect_selected();
        gui.inspect_selected();
        assert_eq!(gui.app.workforce.keepers[0].queue.len(), 2);
        gui.drive();
        assert_eq!(gui.app.clock.tick, before);
        assert!(!gui.app.apiaries[0].hives[0].obs.seen());
        frame(&mut gui, &ctx, key_press(Key::V), false);
        assert_eq!(gui.view, GuiView::Overworld);
    }

    #[test]
    fn explicit_skip_stops_at_the_first_keeper_completion() {
        let mut gui = gui_with_two_hives();
        gui.inspect_selected();
        gui.inspect_selected();
        gui.start_skip();
        for _ in 0..100_000 {
            gui.run_skip();
            if gui.skipping.is_none() {
                break;
            }
        }
        assert!(gui.skipping.is_none());
        assert_eq!(gui.app.workforce.completed, 1);
        assert_eq!(gui.app.workforce.keepers[0].queue.len(), 1);
        assert!(gui.app.apiaries[0].hives[0].obs.seen());
    }

    #[test]
    fn quick_load_clears_skip_even_with_the_same_pending_completion() {
        let mut gui = gui_with_two_hives();
        gui.inspect_selected();
        let saved_tick = gui.app.clock.tick;
        let saved_speed = gui.app.speed;
        let dir = std::env::temp_dir().join(format!("bee_quick_skip_{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        assert!(gui.app.save_to_slot_in(crate::app::SaveSlot::Quick, &dir));
        gui.app.clock.advance();
        gui.start_skip();
        gui.acc = Duration::from_secs(1);
        gui.load_game_in(&dir);
        std::fs::remove_file(crate::app::SaveSlot::Quick.path_in(&dir)).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        assert_eq!(gui.app.clock.tick, saved_tick);
        assert_eq!(gui.app.speed, saved_speed);
        assert!(gui.app.workforce.any_busy());
        assert_eq!(gui.app.workforce.completed, 0);
        assert!(gui.skipping.is_none());
        assert_eq!(gui.acc, Duration::ZERO);
    }

    #[test]
    fn keeper_management_windows_handle_staff_and_empty_yards() {
        let mut gui = gui_with_two_hives();
        gui.app.wallet = 10_000;
        let candidate = gui.app.staff_candidates().remove(0);
        gui.app.hire_keeper(candidate.id);
        gui.keepers_open = true;
        let ctx = egui::Context::default();
        for empty in [false, true] {
            if empty {
                gui.app.apiaries[0].hives.clear();
            }
            let _ = ctx.run_ui(screen(1600.0, 1000.0), |ui| {
                gui.records_ui(ui);
                gui.breeding_ui(ui);
                gui.staff_ui(ui);
                gui.business_ui(ui);
                gui.keepers_window(ui.ctx());
            });
        }
        assert_eq!(gui.app.workforce.keepers.len(), 2);
    }

    #[test]
    fn breeding_controls_unlock_rear_and_reserve_queens_for_use_and_sale() {
        use crate::app::breeding::RearedQueen;
        use crate::app::keepers::Work;
        let mut gui = gui_with_two_hives();
        gui.app.wallet = 3000;
        gui.app.buy_record_keeping();
        let queen = gui
            .app
            .current_hive()
            .queen
            .daughter(100, Default::default());
        gui.app
            .workforce
            .breeding
            .queens
            .push(RearedQueen { apiary: 0, queen });
        gui.app.workforce.breeding.queens.push(RearedQueen {
            apiary: 0,
            queen: gui
                .app
                .current_hive()
                .queen
                .daughter(101, Default::default()),
        });
        let ctx = egui::Context::default();
        for label in [
            "Buy queen rearing ($500)",
            "Queue batch from selected breeder ($80)",
            "Introduce to selected hive",
            "Sell ($60)",
        ] {
            let _ = ctx.run_ui(screen(1200.0, 1600.0), |ui| gui.breeding_ui(ui));
            let out = ctx.run_ui(screen(1200.0, 1600.0), |ui| gui.breeding_ui(ui));
            let pos = text_at(&out.shapes, label).unwrap_or_else(|| panic!("missing {label}"));
            let mut input = screen(1200.0, 1600.0);
            input.events = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ];
            let _ = ctx.run_ui(input, |ui| gui.breeding_ui(ui));
        }
        assert!(gui.app.workforce.breeding.unlocked);
        assert!(gui.app.workforce.breeding.queens.is_empty());
        let jobs = &gui.app.workforce.keepers[0].queue;
        assert_eq!(jobs.len(), 3);
        assert!(matches!(jobs[0].work, Work::RearQueens { .. }));
        assert!(matches!(jobs[1].work, Work::RequeenReared { .. }));
        assert!(matches!(jobs[2].work, Work::SellRearedQueen { .. }));
        assert!(jobs[1].reserved.as_ref().unwrap().queen.is_some());
        assert!(jobs[2].reserved.as_ref().unwrap().queen.is_some());
    }

    #[test]
    fn extension_controls_purchase_forecasts_and_queue_sensors_and_conditions() {
        use crate::app::keepers::{FollowCondition, Work};
        use crate::app::records::Instrument;
        let mut gui = gui_with_two_hives();
        gui.app.wallet = 2000;
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|s| s.animation_time = 0.0);
        for label in [
            "Seasonal forecast",
            "Buy next month's regional outlook ($50)",
            "Queue install ($40)",
            "Queue install ($200)",
            "Conditional follow-ups",
            "If queenless: standard queen",
        ] {
            let _ = ctx.run_ui(screen(1200.0, 2000.0), |ui| gui.records_ui(ui));
            let out = ctx.run_ui(screen(1200.0, 2000.0), |ui| gui.records_ui(ui));
            let pos = text_at(&out.shapes, label).unwrap_or_else(|| panic!("missing {label}"));
            let mut input = screen(1200.0, 2000.0);
            input.events = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ];
            let _ = ctx.run_ui(input, |ui| gui.records_ui(ui));
            if gui.pending_work.is_some() {
                readiness::click_plan(&mut gui, "Queue work");
            }
        }
        assert!(gui.app.workforce.forecast.is_some());
        let jobs = &gui.app.workforce.keepers[0].queue;
        assert_eq!(jobs.len(), 3);
        assert!(matches!(
            jobs[0].work,
            Work::Install(Instrument::Probe { .. })
        ));
        assert_eq!(jobs[1].work, Work::Install(Instrument::Acoustic));
        assert!(matches!(
            jobs[2].work,
            Work::InspectThen {
                condition: FollowCondition::Queenless,
                ..
            }
        ));
    }

    #[test]
    fn keeper_markers_stay_near_their_location_with_large_staff() {
        let mut gui = gui_with_two_hives();
        let template = gui.app.workforce.keepers[0].clone();
        gui.app.workforce.keepers = (0..32)
            .map(|i| {
                let mut k = template.clone();
                k.name = format!("Keeper {i}");
                k.at = (1000, 1000);
                k
            })
            .collect();
        gui.app.workforce.keepers[31].at = (0, 0);
        gui.app.workforce.selected = 31;
        let ctx = egui::Context::default();
        let draw = |gui: &GuiApp| {
            ctx.run_ui(screen(480.0, 360.0), |ui| {
                let view = hex::HexView::new(ui.max_rect().center(), vec2(0.0, 0.0), 20.0);
                gui.keeper_markers(ui, &view);
            })
        };
        let _ = draw(&gui);
        let out = draw(&gui);
        let p = text_at(&out.shapes, "Keeper 31: IDLE [0]")
            .expect("a visible keeper must not disappear because of their staff index");
        assert!((p.y - 180.0).abs() < 60.0);
        gui.app.workforce.keepers[31].journey = Some(crate::app::keepers::Journey {
            from: (-20, 0),
            to: (20, 0),
            remaining: 50,
            total: 100,
        });
        let out = draw(&gui);
        let p = text_at(&out.shapes, "Keeper 31: working [0]")
            .expect("a keeper driving through the viewport must remain visible");
        assert!(p.distance(egui::pos2(240.0, 180.0)) < 60.0);
        gui.app.workforce.keepers[31].journey = None;
        for k in &mut gui.app.workforce.keepers {
            k.at = (0, 0);
        }
        let out = draw(&gui);
        let text = laid_out_text(&out.shapes);
        assert!(text.iter().any(|s| s.contains("Keeper 31")));
        assert!(text.iter().any(|s| s.contains("+31")));
    }

    #[test]
    fn keeper_management_fits_small_windows_and_scrolls_large_operations() {
        use crate::app::keepers::Work;
        use crate::app::staff::{Rule, StandingOrder};

        let mut gui = gui_with_two_hives();
        gui.app.workforce.breeding.unlocked = true;
        for _ in 0..20 {
            gui.app.queue_work(0, 0, Work::Inspect);
        }
        let template = gui.app.workforce.keepers[0].clone();
        gui.app.workforce.keepers = (0..32)
            .map(|i| {
                let mut k = template.clone();
                k.name = format!("Keeper {i}");
                k
            })
            .collect();
        gui.app.workforce.keepers[0].orders = Rule::ALL
            .into_iter()
            .map(|rule| StandingOrder {
                enabled: true,
                rule,
                threshold: 3.0,
                priority: 10,
                cost_cap: 100,
            })
            .collect();
        gui.keepers_open = true;
        for (w, h, light) in [
            (360.0, 360.0, false),
            (360.0, 360.0, true),
            (480.0, 360.0, false),
            (800.0, 600.0, false),
            (1600.0, 900.0, false),
            (1600.0, 900.0, true),
        ] {
            for section in keepers::KeeperSection::ALL {
                let ctx = egui::Context::default();
                ctx.set_visuals(if light {
                    egui::Visuals::light()
                } else {
                    egui::Visuals::dark()
                });
                ctx.all_styles_mut(|s| s.animation_time = 0.0);
                control_tests::select_keeper_section(&mut gui, &ctx, vec2(w, h), section);
                let bounds = ctx
                    .memory(|m| m.area_rect(egui::Id::new(Some("Keepers and jobs"))))
                    .unwrap();
                let mut seen = Vec::new();
                // Sweep each management pane, including a jump to the last keeper.
                for delta in std::iter::once(0.0)
                    .chain(std::iter::repeat_n(-100.0, 25))
                    .chain([-100_000.0, 0.0])
                {
                    let mut input = screen(w, h);
                    input.events = vec![
                        egui::Event::PointerMoved(bounds.center_bottom() - vec2(0.0, 30.0)),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: vec2(0.0, delta),
                            phase: egui::TouchPhase::Move,
                            modifiers: Modifiers::NONE,
                        },
                    ];
                    let out = ctx.run_ui(input, |ui| gui.keepers_window(ui.ctx()));
                    for cs in &out.shapes {
                        if let egui::Shape::Text(t) = &cs.shape {
                            let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                            if rect.intersects(cs.clip_rect) {
                                assert!(
                                    rect.left() >= cs.clip_rect.left() - 1.0
                                        && rect.right() <= cs.clip_rect.right() + 1.0,
                                    "{} clips {:?} horizontally at {w}x{h}: {rect:?}, clip {:?}",
                                    section.label(),
                                    t.galley.job.text,
                                    cs.clip_rect
                                );
                                seen.push(t.galley.job.text.clone());
                            }
                        }
                    }
                }
                let expected = match section {
                    keepers::KeeperSection::Jobs => "Job results",
                    keepers::KeeperSection::Records => "Colony notebook",
                    keepers::KeeperSection::Breeding => "Queue batch from selected breeder",
                    keepers::KeeperSection::Staff => "Add: ",
                    keepers::KeeperSection::Contracts => "Accept",
                    keepers::KeeperSection::Accounts => "Seasonal accounts",
                    keepers::KeeperSection::Incidents => "No recorded discoveries.",
                };
                assert!(
                    seen.iter().any(|s| s.starts_with(expected)),
                    "{} was not exercised at {w}x{h}: {seen:?}",
                    section.label()
                );
            }
        }
    }
}
