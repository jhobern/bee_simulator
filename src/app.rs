use std::time::{Duration, Instant};

use rand::rngs::StdRng;
use rand::SeedableRng;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use serde::{Deserialize, Serialize};

use crate::sim::{Apiary, Clock, Hive, HiveSettings, MsgLevel, Season, Terrain, Weather, World};

/// Where a saved game is written to / read from. Binary format (see
/// [`App::encode_save`]), no longer the old human-readable JSON.
pub const SAVE_PATH: &str = "bee_save.dat";

/// Magic bytes + format version prefixing every save file, so a future format
/// change can be detected (and old/foreign files rejected) cleanly.
const SAVE_MAGIC: &[u8; 4] = b"BEEB";
const SAVE_VERSION: u8 = 2;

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

/// A single player-adjustable colony setting, in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingField {
    Season,
    PollenRatio,
    Gatherer,
    Builder,
    Water,
    Scout,
    EggRate,
    TargetEmpty,
    ScoutRange,
}

impl SettingField {
    pub const ALL: [SettingField; 9] = [
        SettingField::Season,
        SettingField::PollenRatio,
        SettingField::Gatherer,
        SettingField::Builder,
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
            SettingField::Builder => "Builders",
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
            SettingField::Builder => s.builder_frac,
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

pub struct App {
    pub world: World,
    pub apiaries: Vec<Apiary>,
    /// Index of the apiary the player is currently viewing.
    pub sel_apiary: usize,
    /// Index (within the selected apiary) of the hive the player is currently
    /// viewing / interacting with.
    pub sel_hive: usize,
    pub clock: Clock,
    pub weather: Weather,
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
    rng: StdRng,
}

/// The persistable slice of the game — everything needed to restore play,
/// leaving out purely-runtime bits like the RNG and the quit flag.
#[derive(Serialize, Deserialize)]
pub struct SaveGame {
    world: World,
    apiaries: Vec<Apiary>,
    #[serde(default)]
    sel_apiary: usize,
    #[serde(default)]
    sel_hive: usize,
    clock: Clock,
    weather: Weather,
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

impl App {
    pub fn new() -> Self {
        Self::with_seed(rand::random())
    }

    /// Build a fresh game from an explicit world seed. `new` uses a random one;
    /// tests use a fixed seed so their assertions are deterministic.
    pub fn with_seed(seed: u32) -> Self {
        let mut rng = StdRng::seed_from_u64(seed as u64);
        let world = World::generate(260, 170, seed, &mut rng);
        let clock = Clock::new();
        let mut hive = Hive::new(world.hive_pos, clock.tick, &mut rng);
        hive.water_source = world.nearest_water(world.hive_pos);
        let cursor = world.hive_pos;
        App {
            world,
            apiaries: vec![Apiary::with_hive(hive)],
            sel_apiary: 0,
            sel_hive: 0,
            clock,
            weather: Weather::new(),
            cursor,
            zoom: 2,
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
    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_secs(4)));
    }

    /// The current status message, if one is set and hasn't expired yet.
    pub fn toast(&self) -> Option<&str> {
        match &self.toast {
            Some((m, exp)) if Instant::now() < *exp => Some(m.as_str()),
            _ => None,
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

    /// Capture the current game state into a serialisable snapshot.
    pub fn save_snapshot(&self) -> SaveGame {
        SaveGame {
            world: self.world.clone(),
            apiaries: self.apiaries.clone(),
            sel_apiary: self.sel_apiary,
            sel_hive: self.sel_hive,
            clock: self.clock,
            weather: self.weather,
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
    /// flag as they are).
    pub fn apply_snapshot(&mut self, save: SaveGame) {
        self.world = save.world;
        self.apiaries = save.apiaries;
        self.sel_apiary = save.sel_apiary.min(self.apiaries.len().saturating_sub(1));
        let hive_count = self
            .apiaries
            .get(self.sel_apiary)
            .map_or(0, |a| a.hives.len());
        self.sel_hive = save.sel_hive.min(hive_count.saturating_sub(1));
        for ap in &mut self.apiaries {
            for hive in &mut ap.hives {
                hive.normalize_frames();
            }
        }
        self.clock = save.clock;
        self.weather = save.weather;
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
    fn save_game(&mut self) {
        self.write_save(format!("Game saved to {SAVE_PATH}"));
    }

    /// Autosave triggered when the season rolls over.
    pub fn autosave(&mut self) {
        self.write_save("Autosaved \u{2014} new season".to_string());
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

    /// Restore the game from `SAVE_PATH`, if it exists and parses.
    fn load_game(&mut self) {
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
    /// light) or in the cold the colony stays home.
    fn forage_factor(&self) -> f32 {
        let light = self.clock.light();
        let temp = self.weather.temperature(&self.clock);
        let warmth = ((temp - FORAGE_COLD_CUTOFF) / (FORAGE_WARM_ENOUGH - FORAGE_COLD_CUTOFF))
            .clamp(0.0, 1.0);
        self.weather.sky.forage_factor() * light * warmth
    }

    pub fn tick(&mut self) {
        self.clock.advance();
        self.weather.update(&self.clock, &mut self.rng);
        self.world.regenerate(&self.clock);
        let ff = self.forage_factor();
        let temp = self.weather.temperature(&self.clock);
        // The colony economy and the foraging simulation both run every tick
        // for *every* hive in *every* apiary, regardless of which view the
        // player is watching, so the whole world stays alive in the background.
        // Hives in the same apiary work the shared surrounding landscape, so
        // crowding one apiary depletes its own flowers (within-apiary
        // competition falls straight out of the shared `self.world`). Only the
        // extra hive-interior animation is view-gated to the one open hive.
        //
        // Sky-derived factors are captured up front as plain values so the loop
        // below can borrow `self.apiaries` mutably while these are in hand, and
        // each hive is indexed directly (rather than via `current_hive_mut`) so
        // the hive and `self.world` / `self.clock` / `self.rng` are borrowed as
        // disjoint fields.
        let flight = self.weather.sky.flight_speed_factor();
        let scout = self.weather.sky.scout_range_factor();
        let rain = self.weather.sky.rain_kind();
        let (sa, sh) = (self.sel_apiary, self.sel_hive);
        let interior_open = self.view == ViewMode::Hive;
        let mut sel_banner = None;
        for (ai, ap) in self.apiaries.iter_mut().enumerate() {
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
        self.cursor.0 = (self.cursor.0 + dx).clamp(0, self.world.w - 1);
        self.cursor.1 = (self.cursor.1 + dy).clamp(0, self.world.h - 1);
    }

    fn toggle_pause(&mut self) {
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
            KeyCode::Char('+') | KeyCode::Char('=') => self.zoom = (self.zoom + 1).min(4),
            KeyCode::Char('-') | KeyCode::Char('_') => {
                self.zoom = self.zoom.saturating_sub(1).max(1)
            }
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
            _ => {}
        }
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
            KeyCode::Char('s') => self.settings_mode = true,
            _ => {}
        }
    }

    /// The index of an apiary standing on `pos`, if any. For now a single apiary
    /// lives at the world's home tile; this is where multi-apiary placement will
    /// resolve which icon the cursor is over.
    fn apiary_at(&self, pos: (i32, i32)) -> Option<usize> {
        if pos == self.world.hive_pos && !self.apiaries.is_empty() {
            Some(0)
        } else {
            None
        }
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
        let Some((dx, dy)) = self.apiaries[a].next_slot_offset() else {
            self.set_toast(format!(
                "Apiary is full ({} hives max)",
                crate::sim::MAX_HIVES_PER_APIARY
            ));
            return;
        };
        let base = self.world.hive_pos;
        let pos = (
            (base.0 + dx).clamp(0, self.world.w - 1),
            (base.1 + dy).clamp(0, self.world.h - 1),
        );
        let mut hive = Hive::new(pos, self.clock.tick, &mut self.rng);
        hive.water_source = self.world.nearest_water(pos);
        self.apiaries[a].hives.push(hive);
        self.sel_hive = self.apiaries[a].hives.len() - 1;
        let n = self.apiaries[a].hives.len();
        self.set_toast(format!("New hive added \u{2014} {n} in this apiary"));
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
            KeyCode::Char('b') => {
                self.current_hive_mut().add_box();
            }
            KeyCode::Char('H') => {
                self.current_hive_mut().add_half_box();
            }
            KeyCode::Char('B') => {
                self.current_hive_mut().remove_box();
            }
            KeyCode::Char('e') => self.current_hive_mut().toggle_excluder(),
            KeyCode::Char('s') => self.settings_mode = true,
            _ => {}
        }
    }

    /// Pick up the selected frame for relocation, or — if a frame is already
    /// held — drop it onto the current selection, swapping the two frames'
    /// contents. Picking up and dropping the same frame just cancels.
    fn toggle_frame_swap(&mut self) {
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
            | SettingField::Builder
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
            SettingField::Gatherer => (
                s.gatherer_frac,
                s.builder_frac + s.water_frac + s.scout_frac,
            ),
            SettingField::Builder => (
                s.builder_frac,
                s.gatherer_frac + s.water_frac + s.scout_frac,
            ),
            SettingField::Water => (
                s.water_frac,
                s.gatherer_frac + s.builder_frac + s.scout_frac,
            ),
            SettingField::Scout => (
                s.scout_frac,
                s.gatherer_frac + s.builder_frac + s.water_frac,
            ),
            _ => return,
        };
        let ceiling = (1.0 - others).max(0.0);
        let new_val = (cur + delta).clamp(0.0, ceiling);
        match field {
            SettingField::Gatherer => s.gatherer_frac = new_val,
            SettingField::Builder => s.builder_frac = new_val,
            SettingField::Water => s.water_frac = new_val,
            SettingField::Scout => s.scout_frac = new_val,
            _ => {}
        }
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
        if let Some((level, msg)) = self.current_hive_mut().take_banner() {
            self.set_banner(level, msg);
        }
    }
}
