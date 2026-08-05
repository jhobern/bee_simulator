//! The `eframe`/`egui` graphical front-end.
//!
//! This is a thin cartoony *view* over the exact same simulation the terminal
//! UI drives: it owns an [`App`] and advances it with the same time-accumulator
//! tick loop as `main.rs`, then renders it with hexagons instead of characters.
//! No simulation logic lives here.

mod comb;
mod forage;
mod hex;
mod overlay;
mod overview;
mod palette;
mod world;
mod yard;

use std::time::{Duration, Instant};

use egui::{Color32, Key, RichText, Vec2, vec2};

use crate::App;
use crate::app::{Speed, ViewMode};
use crate::sim::time::TICKS_PER_DAY;

/// Overworld zoom limits: the hex centre-to-corner radius in pixels. The floor
/// is deliberately tiny so the player can pull right back and frame the whole
/// Tasmania island at once; the overworld draw loop uses viewport culling plus a
/// level-of-detail stride so that wide view stays cheap despite the huge grid.
const MIN_ZOOM: f32 = 0.3;
const MAX_ZOOM: f32 = 60.0;

/// The smallest overworld zoom (hex centre-to-corner radius, in pixels) that
/// still frames the whole `w`×`h` world within `avail`, leaving a slim ocean
/// border. The overworld's linear map scales tile-space by `1.5·size` across and
/// `√3·size` down (see [`hex::HexView`]), so the world spans `w·1.5·size` by
/// `h·√3·size` pixels; this returns the largest `size` fitting both, trimmed a
/// touch so a little sea shows around the island. It's the zoom-out floor, so
/// you can't pull back past the framed island into an empty sea.
fn fit_zoom(avail: Vec2, w: i32, h: i32) -> f32 {
    let sx = avail.x / (w.max(1) as f32 * 1.5);
    let sy = avail.y / (h.max(1) as f32 * hex::SQRT3);
    (sx.min(sy) * 0.92).max(0.01)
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

/// Foragers in their final approach to `tile` (gliding in from off-scene),
/// pooled across all hives and apiaries. `sub_tick` is the renderer's fraction
/// toward the next simulation tick, so their glide advances smoothly between
/// ticks. See [`crate::sim::hive::Hive::bees_arriving`].
pub(super) fn bees_arriving(app: &App, tile: (i32, i32), sub_tick: f32) -> Vec<(f32, u64)> {
    let tick = app.clock.tick as f64 + sub_tick as f64;
    app.apiaries
        .iter()
        .flat_map(|ap| ap.hives.iter())
        .flat_map(|h| h.bees_arriving(tile, tick))
        .collect()
}

/// Foragers that have just lifted off `tile` — heading home or hopping to a
/// neighbouring patch — climbing out of the scene, pooled across all hives and
/// apiaries. `sub_tick` smooths their climb between simulation ticks.
pub(super) fn bees_departing(app: &App, tile: (i32, i32), sub_tick: f32) -> Vec<(f32, u64)> {
    let tick = app.clock.tick as f64 + sub_tick as f64;
    app.apiaries
        .iter()
        .flat_map(|ap| ap.hives.iter())
        .flat_map(|h| h.bees_departing(tile, tick))
        .collect()
}

/// Which hex view the GUI is currently showing.
#[derive(Clone, Copy, PartialEq)]
enum GuiView {
    Overworld,
    /// The selected apiary's yard: its hives standing in a row as little box
    /// stacks, with ambient foragers (reached by selecting an apiary marker).
    Yard,
    Comb,
    /// The forage scene for the selected resource tile (reached with `s` from
    /// the overworld).
    Forage,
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

/// The `(dx, dy)` tile step for moving one flat-top hex in `dir` from column
/// `x`. The two "diagonal" pairs depend on the column's parity because odd
/// columns sit half a hex lower in the brick-wall layout.
fn hex_step(x: i32, dir: HexDir) -> (i32, i32) {
    let odd = x.rem_euclid(2) == 1;
    match dir {
        HexDir::N => (0, -1),
        HexDir::S => (0, 1),
        HexDir::Ne => if odd { (1, 0) } else { (1, -1) },
        HexDir::Se => if odd { (1, 1) } else { (1, 0) },
        HexDir::Nw => if odd { (-1, 0) } else { (-1, -1) },
        HexDir::Sw => if odd { (-1, 1) } else { (-1, 0) },
    }
}

/// The eframe application: the simulation plus GUI-only view state.
struct GuiApp {
    app: App,
    view: GuiView,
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
    last: Instant,
    acc: Duration,
}

impl GuiApp {
    fn new() -> Self {
        let mut app = App::new();
        app.running = true;
        app.speed = Speed::X1;
        // Start the camera centred on the first apiary (fall back to the hive).
        let (fx, fy) = app
            .apiaries
            .first()
            .map(|a| a.pos)
            .unwrap_or(app.world.hive_pos);
        Self {
            app,
            view: GuiView::Overworld,
            world_size: 12.0,
            min_zoom: MIN_ZOOM,
            cam: vec2(fx as f32 + 0.5, fy as f32 + 0.5),
            overview: overview::MapOverview::new(),
            last: Instant::now(),
            acc: Duration::ZERO,
        }
    }

    /// Advance the simulation by wall-clock time, mirroring `main.rs`'s loop:
    /// step at the current speed's cadence, capped per frame so a hitch can't
    /// spiral into a flood of catch-up ticks.
    fn drive(&mut self) {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last);
        self.last = now;

        // Keep the sim's view in sync so interior animation only runs when the
        // comb is on screen (matches the TUI's gating).
        self.app.view = match self.view {
            GuiView::Comb => ViewMode::Hive,
            GuiView::Yard => ViewMode::Apiary,
            GuiView::Overworld | GuiView::Forage => ViewMode::Overworld,
        };

        let Some(per) = self.app.speed.tick_interval() else {
            return;
        };
        self.acc += elapsed;
        let mut steps = 0;
        while self.acc >= per && steps < 16 {
            self.app.tick();
            self.acc -= per;
            steps += 1;
        }
        // Drop any backlog beyond the per-frame budget.
        if self.acc > per {
            self.acc = Duration::ZERO;
        }
    }

    /// How far (0..1) the wall clock has advanced from the last simulation tick
    /// toward the next, so the renderer can interpolate motion smoothly between
    /// ticks. Zero when paused (no next tick is scheduled).
    fn sub_tick(&self) -> f32 {
        match self.app.speed.tick_interval() {
            Some(per) if !per.is_zero() => {
                (self.acc.as_secs_f64() / per.as_secs_f64()).clamp(0.0, 1.0) as f32
            }
            _ => 0.0,
        }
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

        ctx.input(|i| {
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
            // Hex-shaped movement cluster (s in the centre), rotated to fit the
            // flat-top overworld: w=N, e=NE, d=SE, x=S, z=SW, a=NW.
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
            if i.key_pressed(Key::Escape) {
                close_forage = true;
            }
            if i.key_pressed(Key::Space) {
                toggle_pause = true;
            }
            if i.key_pressed(Key::Tab) {
                switch_view = true;
            }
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
            if i.key_pressed(Key::Equals) || i.key_pressed(Key::Plus) {
                self.world_size = (self.world_size * 1.15).clamp(self.min_zoom, MAX_ZOOM);
            }
            if i.key_pressed(Key::Minus) {
                self.world_size = (self.world_size / 1.15).clamp(self.min_zoom, MAX_ZOOM);
            }
        });

        if switch_view {
            // Tab drills toward the comb and back out to the map.
            self.view = match self.view {
                GuiView::Overworld | GuiView::Forage | GuiView::Yard => GuiView::Comb,
                GuiView::Comb => GuiView::Overworld,
            };
        }
        // `s` / Enter drill inward, Esc steps back out. On the overworld they act
        // on the cursor tile: open the apiary's yard if one sits there, else its
        // forage scene. In the yard they open the selected hive's comb; in the
        // forage scene or yard they (and Esc) return outward.
        match self.view {
            GuiView::Overworld if toggle_forage => {
                if let Some(ai) = self.app.apiaries.iter().position(|a| a.pos == self.app.cursor) {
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
                if !self.app.apiaries[self.app.sel_apiary].hives.is_empty() {
                    self.view = GuiView::Comb;
                }
            }
            GuiView::Yard if close_forage => self.view = GuiView::Overworld,
            GuiView::Comb if close_forage => self.view = GuiView::Yard,
            GuiView::Forage if toggle_forage || close_forage => {
                self.view = GuiView::Overworld;
            }
            _ => {}
        }
        if toggle_pause {
            self.app.speed = if self.app.speed == Speed::Paused {
                Speed::X1
            } else {
                Speed::Paused
            };
        }
        if let Some(s) = speed_pick {
            self.app.speed = s;
        }

        if self.view == GuiView::Overworld && let Some(dir) = hex_move {
            let (sx, sy) = hex_step(self.app.cursor.0, dir);
            let nx = (self.app.cursor.0 + sx).clamp(0, self.app.world.w - 1);
            let ny = (self.app.cursor.1 + sy).clamp(0, self.app.world.h - 1);
            self.app.cursor = (nx, ny);
        }

        if dx != 0 || dy != 0 {
            match self.view {
                GuiView::Comb => self.app.current_hive_mut().select_frame_dir(dx, dy),
                GuiView::Yard => {
                    let hives = self.app.apiaries[self.app.sel_apiary].hives.len();
                    if hives > 0 {
                        let sel = self.app.sel_hive as i32 + dx;
                        self.app.sel_hive = sel.clamp(0, hives as i32 - 1) as usize;
                    }
                }
                GuiView::Overworld => {
                    let nx = (self.app.cursor.0 + dx).clamp(0, self.app.world.w - 1);
                    let ny = (self.app.cursor.1 + dy).clamp(0, self.app.world.h - 1);
                    self.app.cursor = (nx, ny);
                }
                GuiView::Forage => {}
            }
        }
    }

    fn hud(&mut self, ui: &mut egui::Ui) {
        let a = &self.app;
        let hdr = |ui: &mut egui::Ui, s: &str| {
            ui.label(RichText::new(s).strong().color(Color32::from_rgb(240, 210, 120)));
        };

        hdr(ui, "🐝 Bee Simulator");
        ui.separator();

        let clock = &a.clock;
        ui.label(format!(
            "{} · {} · day {} of month",
            clock.month().name(),
            clock.season().name(),
            clock.day_of_month() + 1
        ));
        ui.label(format!("Year day {}", clock.day_of_year() + 1));
        let (hh, mm) = clock.hhmm();
        ui.label(format!("Time {hh:02}:{mm:02} · daylight {:.0}%", clock.light() * 100.0));
        ui.label(format!("Speed: {}", a.speed.label()));
        ui.separator();

        let view = match self.view {
            GuiView::Overworld => "Overworld",
            GuiView::Yard => "Apiary yard",
            GuiView::Comb => "Hive comb",
            GuiView::Forage => "Forage scene",
        };
        hdr(ui, &format!("View: {view}"));
        ui.label("Tab — switch view");
        ui.label("Space — pause/resume");
        ui.label("1–5 — speed 1×/2×/4×/8×/16×");
        match self.view {
            GuiView::Overworld => {
                ui.label("Arrows / a·w·e·d·x·z — move cursor");
                ui.label("s / Enter — forage tile · open apiary");
                ui.label("Scroll / + − — zoom · Drag — pan");
                ui.label("Click tile — cursor · again — forage");
                ui.label("Click an apiary — open its yard");
            }
            GuiView::Yard => {
                ui.label("← → — select hive");
                ui.label("s / Enter · click — open the hive");
                ui.label("Esc — back to the overworld");
            }
            GuiView::Comb => {
                ui.label("Arrows — move over frames");
                ui.label("Esc — back to the apiary yard");
            }
            GuiView::Forage => {
                ui.label("Esc / s — back to the overworld");
            }
        }
    }

    /// The colony status dashboard (right panel): whole-operation totals, the
    /// selected apiary, and a full readout for the selected hive — population
    /// and foragers out, queen state, brood, stores and nest temperature — so
    /// the player can read the colony's health at a glance.
    fn status_panel(&self, ui: &mut egui::Ui) {
        let a = &self.app;
        let hdr = |ui: &mut egui::Ui, s: &str| {
            ui.label(RichText::new(s).strong().color(Color32::from_rgb(240, 210, 120)));
        };
        // A "label: value" row with the value emphasised.
        let kv = |ui: &mut egui::Ui, k: &str, v: String| {
            ui.horizontal(|ui| {
                ui.label(k);
                ui.label(RichText::new(v).strong());
            });
        };

        // --- Whole operation ------------------------------------------------
        let hives: usize = a.apiaries.iter().map(|ap| ap.hives.len()).sum();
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
        let packed: u64 = a.apiaries.iter().map(|ap| ap.stores.packed_jars as u64).sum();

        hdr(ui, "Colony");
        kv(ui, "Apiaries", format!("{}", a.apiaries.len()));
        kv(ui, "Hives", format!("{hives}"));
        kv(ui, "Bees", format!("{bees}"));
        kv(ui, "Comb honey", format!("{comb_honey} u"));
        kv(ui, "Bulk honey", format!("{bulk} u"));
        kv(ui, "Packed jars", format!("{packed}"));
        kv(ui, "Wallet", format!("${}", a.wallet));
        ui.label(
            RichText::new(format!(
                "Market  comb ${:.1} · bulk ${:.1} · jar ${:.1}",
                a.market.comb, a.market.bulk, a.market.jar
            ))
            .weak(),
        );
        ui.separator();

        // --- Selected apiary ------------------------------------------------
        if let Some(ap) = a.apiaries.get(a.sel_apiary) {
            let yard_pop: usize = ap.hives.iter().map(|h| h.population()).sum();
            hdr(ui, &format!("Apiary · {}", ap.region().name()));
            kv(ui, "At tile", format!("({}, {})", ap.pos.0, ap.pos.1));
            let temp = ap.weather.temperature(&a.clock);
            kv(ui, "Weather", format!("{} · {:.0}°C", ap.weather.sky.name(), temp));
            kv(ui, "Hives", format!("{} · {} bees", ap.hives.len(), yard_pop));
            kv(
                ui,
                "Jars",
                format!("{} empty · {} packed", ap.stores.jars, ap.stores.packed_jars),
            );
            ui.separator();
        }

        // --- Selected hive --------------------------------------------------
        let hive = a.current_hive();
        let c = &hive.counts;
        hdr(
            ui,
            &format!("Hive {}/{}", a.sel_hive + 1, a.current_apiary().hives.len()),
        );

        let pop = hive.population();
        let out = hive.bees_foraging();
        let out_frac = if pop > 0 { out as f32 / pop as f32 } else { 0.0 };
        kv(ui, "Population", format!("{pop}"));
        ui.add(
            egui::ProgressBar::new(out_frac)
                .desired_width(228.0)
                .text(format!("{out} foraging ({:.0}%)", out_frac * 100.0)),
        );

        // Queen state.
        if hive.is_queenless() {
            let msg = match hive.queenless_remaining(a.clock.tick) {
                Some(t) => format!("Queenless · requeens in {:.1}d", t as f32 / TICKS_PER_DAY as f32),
                None => "Queenless".to_string(),
            };
            ui.label(RichText::new(msg).strong().color(Color32::from_rgb(240, 130, 110)));
        } else {
            ui.label(
                RichText::new(format!("Queen laying (frame {})", hive.queen_frame + 1))
                    .color(Color32::from_rgb(240, 140, 200)),
            );
        }

        kv(
            ui,
            "Brood",
            format!("{} egg · {} larva · {} capped", c.eggs, c.larvae, c.capped),
        );
        kv(ui, "Honey", format!("{} u", c.honey));
        kv(ui, "Nectar", format!("{} u", c.nectar));
        kv(ui, "Pollen", format!("{} u", c.pollen));
        kv(ui, "Water", format!("{}", hive.water));

        // Comb build-out: how much of the drawn comb is in use.
        let drawn = c.drawn();
        let used = c.used();
        let comb_frac = if drawn > 0 { used as f32 / drawn as f32 } else { 0.0 };
        ui.add(
            egui::ProgressBar::new(comb_frac)
                .desired_width(228.0)
                .text(format!("{used}/{drawn} cells used · {} box", hive.boxes())),
        );

        // Nest temperature, flagged when it drifts out of the brood's safe band.
        let nest = if hive.nest_overheating() {
            RichText::new(format!("Nest {:.0}°C · overheating", hive.hive_temp))
                .strong()
                .color(Color32::from_rgb(255, 120, 90))
        } else if hive.nest_chilled() {
            RichText::new(format!("Nest {:.0}°C · chilled", hive.hive_temp))
                .strong()
                .color(Color32::from_rgb(120, 180, 255))
        } else {
            RichText::new(format!("Nest {:.0}°C · steady", hive.hive_temp)).weak()
        };
        ui.label(nest);
    }
}

impl eframe::App for GuiApp {
    /// Non-drawing per-frame work: read input and advance the simulation.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_input(ctx);
        self.drive();
        // Keep animating even when the pointer is idle.
        ctx.request_repaint();
    }

    /// Draw the current frame.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::left("hud")
            .resizable(false)
            .exact_size(220.0)
            .show(ui, |ui| self.hud(ui));

        egui::Panel::right("status")
            .resizable(false)
            .exact_size(248.0)
            .show(ui, |ui| self.status_panel(ui));

        egui::CentralPanel::default().show(ui, |ui| match self.view {
            GuiView::Overworld => {
                // The zoom-out floor frames the whole island in the current
                // viewport (with a slim ocean border); clamp before drawing so
                // you can never pull back into an empty sea.
                self.min_zoom =
                    fit_zoom(ui.available_size(), self.app.world.w, self.app.world.h).min(MAX_ZOOM);
                self.world_size = self.world_size.clamp(self.min_zoom, MAX_ZOOM);
                let sub = self.sub_tick();
                let out = world::draw_overworld(
                    ui,
                    &self.app,
                    &mut self.overview,
                    self.cam,
                    self.world_size,
                    sub,
                );
                let view = hex::HexView::new(out.center, self.cam, self.world_size);

                // Drag to pan: shift the camera so the grabbed point follows.
                if out.drag_delta != Vec2::ZERO {
                    self.cam = view.panned(out.drag_delta);
                }

                // Scroll to zoom, keeping the tile under the pointer fixed.
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll != 0.0 && let Some(pivot) = out.hover_pos {
                    let new =
                        (self.world_size * (scroll * 0.004).exp()).clamp(self.min_zoom, MAX_ZOOM);
                    (self.cam, self.world_size) = view.zoomed(pivot, new);
                }

                // A marker click selects that apiary; a plain tile click moves
                // the cursor there, and clicking the tile that's already
                // selected opens its forage scene (the same as `s`/Enter).
                if let Some(ai) = out.clicked_apiary {
                    self.app.sel_apiary = ai.min(self.app.apiaries.len().saturating_sub(1));
                    let hives = self.app.apiaries[self.app.sel_apiary].hives.len();
                    self.app.sel_hive = self.app.sel_hive.min(hives.saturating_sub(1));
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
                    let hives = self.app.apiaries[self.app.sel_apiary].hives.len();
                    if hives > 0 {
                        self.app.sel_hive = hi.min(hives - 1);
                        self.view = GuiView::Comb;
                    }
                }
            }
            GuiView::Comb => comb::draw_comb(ui, &self.app, self.sub_tick()),
            GuiView::Forage => forage::draw_forage(ui, &self.app, self.sub_tick()),
        });
    }
}

/// Launch the graphical front-end. Entry point for the `gui` binary.
pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions::default();
    eframe::run_native(
        "Bee Simulator",
        options,
        Box::new(|_cc| Ok(Box::new(GuiApp::new()))),
    )
}
