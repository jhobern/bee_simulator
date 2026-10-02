//! The hive interior: the selected frame's comb, drawn as a hexagonal
//! honeycomb.

use egui::{Align2, Color32, FontId, Pos2, Sense, Stroke, vec2};

use crate::App;
use crate::sim::interior::{
    CAPPED_TICKS, CELL_UNITS, Cell, EGG_TICKS, FRAME_COLS, LARVA_TICKS,
};
use crate::sim::time::{DAYS_PER_SEASON, TICKS_PER_DAY};
use crate::sim::{HallJob, Resource, Season};

use super::hex::{SQRT3, comb_point, draw_hex, offset_center};
use super::overlay;
use super::palette::{BARE, cell_color};

/// Worker/queen/drone marker colours, matching the terminal theme's hues.
const BEE: Color32 = Color32::from_rgb(245, 214, 45);
const WAGGLE: Color32 = Color32::from_rgb(255, 176, 32);
const NECTAR: Color32 = Color32::from_rgb(232, 196, 96);
const POLLEN: Color32 = Color32::from_rgb(226, 142, 40);
const QUEEN: Color32 = Color32::from_rgb(240, 140, 200);
const DRONE: Color32 = Color32::from_rgb(70, 58, 44);
/// The dark ring drawn behind every creature so it stays legible on any comb.
const RING: Color32 = Color32::from_rgb(24, 18, 8);
/// Most drones ever loafing on one frame, at the high-summer peak.
const DRONE_MAX: u32 = 5;
/// How sharply the marginal drone fades in or out as the season changes the
/// count: it is fully solid once 1/this of the way through its share.
const DRONE_FADE_SHARPNESS: f32 = 10.0;

/// How many attendant workers form the queen's court in the comb view.
const ATTENDANTS: usize = 6;
/// Radius (in comb columns) of the ring the court forms about the queen.
const COURT_RADIUS: f32 = 0.5;
/// A frame-space row is drawn 1.5 hex sizes tall but a column √3 wide, so ring
/// offsets in rows are stretched by this to look round on screen.
const ROW_ASPECT: f32 = SQRT3 / 1.5;
/// How briskly an attendant closes on her spot, per tick of game time.
const COURT_FOLLOW: f32 = 0.6;
/// Ticks an attendant takes to fade in as she joins or out as she leaves.
const COURT_FADE_TICKS: f32 = 10.0;
/// Range of ticks an attendant stays at court before wandering off and being
/// replaced by a fresh worker.
const COURT_TENURE: (f32, f32) = (90.0, 260.0);

/// One worker in the queen's court.
#[derive(Clone, Copy)]
struct Attendant {
    /// Frame-space position.
    pos: (f32, f32),
    /// Her spot's angle in the ring about the queen.
    angle: f32,
    /// Phase of the slow drift of her spot round the ring.
    phase: f32,
    /// Game time at which she leaves the court.
    leave_at: f32,
    /// Walking away, to be replaced once faded out.
    leaving: bool,
    /// 0..1 visibility while joining or leaving.
    alpha: f32,
}

/// Persistent state for the queen's attendant bees. Each holds a spot in a loose
/// ring about the queen that drifts slowly round her, closes on it at a pace set
/// in game time (so the court keeps up at any game speed), and trails a little
/// behind her heading while she walks. Every so often one wanders off and a
/// fresh worker walks in to take her place, as a real court turns over. Lives in
/// the GUI wrapper, not the sim, since it is pure cosmetics.
#[derive(Default)]
pub struct Retinue {
    /// The (hive x, hive y, viewed frame) the court belongs to; when it changes
    /// the court is re-formed about the queen rather than streaking in.
    key: (i32, i32, usize),
    bees: Vec<Attendant>,
    /// Game time (ticks + sub-tick) of the last update.
    last_time: f32,
    /// The queen's position at the last update, to estimate her velocity.
    last_q: (f32, f32),
    /// Her smoothed velocity, in cells per tick.
    vel: (f32, f32),
    /// Xorshift state for the court's cosmetic randomness.
    rng: u64,
}

impl Retinue {
    fn rand(&mut self) -> f32 {
        if self.rng == 0 {
            self.rng = 0x2545_F491_4F6C_DD1D;
        }
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    fn tenure(&mut self, time: f32) -> f32 {
        time + COURT_TENURE.0 + self.rand() * (COURT_TENURE.1 - COURT_TENURE.0)
    }

    /// Re-form the court evenly about the queen at `q`, with staggered tenures
    /// so they don't all turn over together.
    fn form(&mut self, key: (i32, i32, usize), q: (f32, f32), time: f32) {
        self.key = key;
        self.last_time = time;
        self.last_q = q;
        self.vel = (0.0, 0.0);
        self.bees.clear();
        for i in 0..ATTENDANTS {
            let angle = slot_angle(i) + (self.rand() - 0.5) * 0.4;
            let phase = self.rand() * std::f32::consts::TAU;
            let leave_at = self.tenure(time) - self.rand() * COURT_TENURE.0;
            self.bees.push(Attendant {
                pos: ring_point(q, angle, COURT_RADIUS),
                angle,
                phase,
                leave_at,
                leaving: false,
                alpha: 1.0,
            });
        }
    }

    /// Advance the court to game time `time` about the queen at `q`.
    fn update(&mut self, q: (f32, f32), time: f32) {
        let dt = (time - self.last_time).clamp(0.0, 4.0);
        self.last_time = time;
        if dt > 0.0 {
            let raw = ((q.0 - self.last_q.0) / dt, (q.1 - self.last_q.1) / dt);
            let vs = 1.0 - (-0.3 * dt).exp();
            self.vel.0 += (raw.0 - self.vel.0) * vs;
            self.vel.1 += (raw.1 - self.vel.1) * vs;
        }
        self.last_q = q;
        let speed = self.vel.0.hypot(self.vel.1);
        // Eases from 0 (standing) to 1 (walking) so the court's trailing shift
        // swings in and out smoothly instead of lurching at a threshold.
        let w = ((speed - 0.03) / 0.2).clamp(0.0, 1.0);
        let walking = w * w * (3.0 - 2.0 * w);
        let dir = if speed > 1e-4 {
            (self.vel.0 / speed, self.vel.1 / speed)
        } else {
            (0.0, 0.0)
        };
        let follow = 1.0 - (-COURT_FOLLOW * dt).exp();
        for i in 0..self.bees.len() {
            let mut b = self.bees[i];
            if !b.leaving && time >= b.leave_at {
                b.leaving = true;
            }
            let target = if b.leaving {
                b.alpha -= dt / COURT_FADE_TICKS;
                if b.alpha <= 0.0 {
                    // Gone: a fresh worker approaches to take up the spot.
                    b.angle = slot_angle(i) + (self.rand() - 0.5) * 0.4;
                    b.phase = self.rand() * std::f32::consts::TAU;
                    b.pos = ring_point(q, b.angle, COURT_RADIUS * 4.0);
                    b.leave_at = self.tenure(time);
                    b.leaving = false;
                    b.alpha = 0.0;
                }
                ring_point(q, b.angle, COURT_RADIUS * 4.0)
            } else {
                b.alpha = (b.alpha + dt / COURT_FADE_TICKS).min(1.0);
                let a = b.angle + 0.25 * (time * 0.03 + b.phase).sin();
                let p = ring_point(q, a, COURT_RADIUS);
                let lead = 0.35 * walking;
                (p.0 - dir.0 * lead, p.1 - dir.1 * lead)
            };
            b.pos.0 += (target.0 - b.pos.0) * follow;
            b.pos.1 += (target.1 - b.pos.1) * follow;
            self.bees[i] = b;
        }
    }
}

/// The resting angle of court spot `i`, spaced evenly round the queen.
fn slot_angle(i: usize) -> f32 {
    i as f32 * (std::f32::consts::TAU / ATTENDANTS as f32) + 0.6
}

/// The frame-space point `r` columns from `q` at `angle`, round on screen.
fn ring_point(q: (f32, f32), angle: f32, r: f32) -> (f32, f32) {
    (q.0 + angle.cos() * r, q.1 + angle.sin() * r * ROW_ASPECT)
}

/// Draw the currently-selected frame of the current hive as a honeycomb of
/// hexagonal cells, with its living crowd — loafing drones, crawling hall bees
/// (residents milling about plus foragers climbing in from the entrance to
/// stash a load) and the queen — animated over the comb. `sub_tick` (0..1)
/// interpolates that traffic between simulation ticks so it glides smoothly
/// even at low speeds. Fills the given `rect`.
pub fn draw_comb(ui: &mut egui::Ui, app: &App, sub_tick: f32, rect: egui::Rect, retinue: &mut Retinue) {
    let hive = app.current_hive();
    let frame = &hive.frames[hive.selected_frame];
    let cols = FRAME_COLS;
    let rows = frame.rows;

    let resp = ui.allocate_rect(rect, Sense::hover());
    let painter = ui.painter_at(rect);

    // Choose a hex size so the whole frame fits, with a small margin.
    let margin = 12.0;
    let usable_w = (rect.width() - 2.0 * margin).max(16.0);
    let usable_h = (rect.height() - 2.0 * margin).max(16.0);
    // Grid extent in "size" units: width ≈ (cols + 0.5) * √3, height ≈ 1.5*rows + 0.5.
    let size_w = usable_w / ((cols as f32 + 0.5) * SQRT3);
    let size_h = usable_h / (1.5 * rows as f32 + 0.5);
    let size = size_w.min(size_h).max(2.0);

    // Centre the grid in the available rectangle.
    let grid_w = (cols as f32 + 0.5) * SQRT3 * size;
    let grid_h = (1.5 * rows as f32 + 0.5) * size;
    let origin = egui::pos2(
        rect.left() + (rect.width() - grid_w) * 0.5,
        rect.top() + (rect.height() - grid_h) * 0.5,
    );

    // Backing panel.
    painter.rect_filled(rect, 4.0, Color32::from_rgb(40, 33, 24));

    let wax = Stroke::new((size * 0.12).max(0.6), Color32::from_rgb(96, 78, 46));
    let sel = hive.selected_frame;
    for y in 0..rows {
        for x in 0..cols {
            // A cell being built, filled or laid keeps its old look until the
            // bee (or, for a new egg, the queen) working it has walked over and
            // settled — mirroring the terminal view — so nothing pops into place.
            let idx = y * cols + x;
            let cell = hive
                .work_spots
                .iter()
                .find(|w| w.frame == sel && w.idx == idx)
                .map(|w| w.display)
                .unwrap_or_else(|| frame.get(x, y));
            let c = cell_color(cell);
            let center = offset_center(origin, size, x, y);
            // Bare cells are drawn faintly so drawn comb stands out.
            let stroke = if c == BARE {
                Stroke::new((size * 0.08).max(0.4), Color32::from_rgb(70, 58, 40))
            } else {
                wax
            };
            draw_hex(&painter, center, size * 0.96, c, stroke);

            // A small dark dot marks brood (egg/larva/capped) for readability.
            if cell.is_brood() {
                let dot = match cell {
                    Cell::Egg { .. } => Color32::from_rgb(150, 150, 140),
                    Cell::Larva { .. } => Color32::from_rgb(210, 200, 150),
                    _ => Color32::from_rgb(120, 84, 48),
                };
                painter.circle_filled(center, (size * 0.28).max(1.0), dot);
            }
        }
    }

    // The living crowd on this frame, drawn over the comb in the same order the
    // terminal view uses: loafing drones first, then crawling hall bees, then
    // the queen on top. All positions are in frame-space (column, row); a bee
    // resting on a cell sits at that cell's integer coordinates.
    let tick = app.clock.tick;
    let time = tick as f32 + sub_tick;

    // Drones: the fat, dark males loaf on drawn comb through the warm months,
    // most numerous in high summer and gone by winter. Each sits on a cell for
    // a spell, then lumbers a few cells to the next (see `Hive::drone_pos`).
    // As the season shifts their number, the marginal drone fades in or out
    // over the day rather than popping.
    let df = drone_factor(
        app.clock.season(),
        app.clock.day_of_season(),
        DAYS_PER_SEASON,
    );
    let drones = DRONE_MAX as f32 * df;
    for i in 0..drones.ceil() as usize {
        // The count shifts over days, so fade across only the first sliver of
        // each drone's share; a slow fade leaves a ghostly half-drone for days.
        let alpha = ((drones - i as f32) * DRONE_FADE_SHARPNESS).clamp(0.0, 1.0);
        if let Some((dx, dy)) = hive.drone_pos(sel, i, time) {
            let c = comb_point(origin, size, dx, dy);
            let (ring, body) = (RING.gamma_multiply(alpha), DRONE.gamma_multiply(alpha));
            creature(&painter, c, size * 0.44, size * 0.32, ring, body);
        }
    }

    // Hall bees crawling over this frame. A waggle dancer loops a tight
    // figure-eight over its dance-floor cell instead of holding still.
    for b in &hive.hall_bees {
        if b.frame != sel {
            continue;
        }
        let span = b.arrive.saturating_sub(b.depart).max(1) as f32;
        let t = ((tick.saturating_sub(b.depart) as f32 + sub_tick) / span).clamp(0.0, 1.0);
        let mut bx = b.from.0 + (b.to.0 - b.from.0) * t;
        let mut by = b.from.1 + (b.to.1 - b.from.1) * t;
        if let HallJob::Dancing { .. } = b.job {
            let phase = (b.depart % 64) as f32 * 0.1;
            let tt = tick.saturating_sub(b.depart) as f32 + sub_tick;
            let tt = tt * 0.16 + phase;
            bx += (tt * 2.0).sin() * 1.3;
            by += tt.sin() * 1.1;
        }
        // Skip bees down in the entrance approach or up the stack — only the
        // stretch crossing this frame is on the comb.
        if bx < 0.0 || by < 0.0 || bx >= cols as f32 || by >= rows as f32 {
            continue;
        }
        let body = match b.job {
            HallJob::Deliver(Resource::Pollen) => POLLEN,
            HallJob::Deliver(_) => NECTAR,
            HallJob::Dancing { .. } => WAGGLE,
            _ => BEE,
        };
        let c = comb_point(origin, size, bx, by);
        creature(&painter, c, size * 0.34, size * 0.22, RING, body);
    }

    // The queen, larger and unmistakable, on her current frame — drawn at her
    // smoothly-animated position so she strolls the brood nest and, when laying,
    // walks onto the very cell the egg is about to appear in.
    // She reaches another frame face by walking off this one round its edge,
    // so she (and her court) fade out as they leave the comb and fade back in
    // on arrival rather than blinking out.
    let queen = hive
        .queen_anim
        .at(time)
        .filter(|&(qf, _)| qf == sel)
        .map(|(_, p)| p);
    if let Some((qx, qy)) = queen {
        // A small court of attendant workers rings the queen, trailing a little
        // behind her as she walks and slowly turning over (see `Retinue`). The
        // court is re-formed about her whenever the viewed hive/frame changes,
        // and drawn under her so she stays on top.
        let key = (hive.pos.0, hive.pos.1, sel);
        if retinue.key != key || retinue.bees.len() != ATTENDANTS {
            retinue.form(key, (qx, qy), time);
        }
        retinue.update((qx, qy), time);
        for b in &retinue.bees {
            let vis = b.alpha * edge_fade(b.pos.0, b.pos.1, cols, rows);
            if vis > 0.0 {
                let ac = comb_point(origin, size, b.pos.0, b.pos.1);
                let (ring, body) = (RING.gamma_multiply(vis), BEE.gamma_multiply(vis));
                creature(&painter, ac, size * 0.3, size * 0.19, ring, body);
            }
        }

        let vis = edge_fade(qx, qy, cols, rows);
        if vis > 0.0 {
            let c = comb_point(origin, size, qx, qy);
            let (ring, body) = (RING.gamma_multiply(vis), QUEEN.gamma_multiply(vis));
            creature(&painter, c, size * 0.52, size * 0.4, ring, body);
            let dot = Color32::from_rgb(255, 236, 170).gamma_multiply(vis);
            painter.circle_filled(c, (size * 0.14).max(1.0), dot);
        }
    } else {
        // She is off this frame; forget the court so it re-seeds on her when she
        // returns rather than streaking across the comb.
        retinue.bees.clear();
    }

    // Title / frame indicator.
    let title = format!(
        "Frame {}/{}  ·  {} cols × {} rows",
        hive.selected_frame + 1,
        hive.frames.len(),
        cols,
        rows
    );
    painter.text(
        rect.left_top() + vec2(8.0, 6.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(14.0),
        Color32::from_rgb(235, 220, 180),
    );

    // Hovering a cell shows its contents in a panel that follows the pointer.
    if let Some(p) = resp.hover_pos() {
        let w = SQRT3 * size;
        let row = (((p.y - origin.y - size) / (1.5 * size)).round() as i32)
            .clamp(0, rows as i32 - 1) as usize;
        let col = (((p.x - origin.x - (row % 2) as f32 * (w * 0.5) - w * 0.5) / w).round() as i32)
            .clamp(0, cols as i32 - 1) as usize;
        if offset_center(origin, size, col, row).distance(p) <= size * 1.1 {
            overlay::info_box(&painter, p, rect, &cell_info(col, row, frame.get(col, row)));
        }
    }
}

/// Draw a bee, drone or queen: a dark ring for legibility on any comb with a
/// coloured body on top (like the overworld's foragers).
fn creature(painter: &egui::Painter, c: Pos2, ring_r: f32, body_r: f32, ring: Color32, body: Color32) {
    painter.circle_filled(c, ring_r.max(2.0), ring);
    painter.circle_filled(c, body_r.max(1.2), body);
}

/// How visible a creature at frame-space `(x, y)` is: fully opaque over the
/// comb, fading to nothing half a cell past its edge (where the queen slips
/// round a bar onto another frame face).
fn edge_fade(x: f32, y: f32, cols: usize, rows: usize) -> f32 {
    let out_x = (-0.5 - x).max(x - (cols as f32 - 0.5)).max(0.0);
    let out_y = (-0.5 - y).max(y - (rows as f32 - 0.5)).max(0.0);
    (1.0 - out_x.max(out_y) / 0.5).clamp(0.0, 1.0)
}

/// Seasonal share of the drone population loafing on the comb, 0..=1: they
/// build through spring, peak in summer, are evicted across autumn and are gone
/// through winter. Purely a cosmetic weighting (mirrors the terminal view).
fn drone_factor(season: Season, day_of_season: u64, days_per_season: u64) -> f32 {
    let p = (day_of_season as f32 + 0.5) / days_per_season as f32;
    match season {
        Season::Spring => 0.25 + 0.65 * p,
        Season::Summer => 1.0,
        Season::Autumn => (1.0 - p).max(0.0),
        Season::Winter => 0.0,
    }
}

/// The lines shown in the hover inspection panel for comb cell `(x, y)`.
fn cell_info(x: usize, y: usize, cell: Cell) -> Vec<String> {
    let pct = |a: f32| (a / CELL_UNITS * 100.0).clamp(0.0, 100.0);
    let line = match cell {
        Cell::Bare => "Bare wax".to_string(),
        Cell::Comb => "Drawn comb".to_string(),
        Cell::Honey(a) => format!("Ripe honey · {:.0}% full", pct(a)),
        Cell::CappedHoney(a) => format!("Capped honey · {:.0}% full", pct(a)),
        Cell::Nectar(a) => format!("Nectar · {:.0}% full", pct(a)),
        Cell::Pollen(a) => format!("Pollen · {:.0}% full", pct(a)),
        Cell::Syrup(a) => format!("Fed syrup · {:.0}% full", pct(a)),
        Cell::Egg { age } => brood_line("Egg", age, EGG_TICKS, "hatch"),
        Cell::Larva { age } => brood_line("Larva", age, LARVA_TICKS, "cap"),
        Cell::Capped { age } => brood_line("Capped brood", age, CAPPED_TICKS, "emerge"),
    };
    vec![format!("Cell ({x}, {y})"), line]
}

/// Describe a brood cell's development in human terms: how long it has been in
/// this stage (in simulated days) and how far it is toward the next stage,
/// rather than a raw tick count.
fn brood_line(label: &str, age: u32, stage_ticks: u32, next: &str) -> String {
    let days = age as f32 / TICKS_PER_DAY as f32;
    let pct = (age as f32 / stage_ticks as f32 * 100.0).clamp(0.0, 100.0);
    format!("{label} · {days:.1} days ({pct:.0}% to {next})")
}
