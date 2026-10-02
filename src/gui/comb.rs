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

/// How many attendant workers form the queen's court in the comb view.
const ATTENDANTS: usize = 5;

/// Persistent state for the queen's attendant bees. They hold their own
/// positions and ease toward a personal spot in a loose ring around the queen
/// every frame, so they cluster about her like a court and follow when she
/// walks (instead of teleporting when she changes direction, orbiting her, or
/// strung out in a tail). Lives in the GUI wrapper, not the sim, since it is
/// pure cosmetics.
#[derive(Default)]
pub struct Retinue {
    /// The (hive x, hive y, viewed frame) the current positions belong to; when
    /// it changes the court is re-seeded on the queen rather than streaking in.
    key: (i32, i32, usize),
    /// Frame-space position of each attendant.
    pos: Vec<(f32, f32)>,
    /// The queen's position last frame, to estimate her velocity.
    last_q: (f32, f32),
    /// Her velocity (frame-space per second), smoothed, so the court fans out
    /// behind her heading rather than snapping around on every direction change.
    vel: (f32, f32),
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
    // most numerous in high summer and gone by winter. Each is hashed to a slow
    // Lissajous drift around a home cell and only ever shown over drawn comb.
    let df = drone_factor(app.clock.season(), app.clock.day_of_season(), DAYS_PER_SEASON);
    let n_drones = (DRONE_MAX as f32 * df).round() as usize;
    for i in 0..n_drones {
        let seed = (sel as u64)
            .wrapping_mul(0x9E37_79B1)
            .wrapping_add(i as u64 * 0x85EB_CA77);
        let home_x = (seed % cols as u64) as f32;
        let home_y = ((seed / cols as u64) % rows as u64) as f32;
        let ph = i as f32 * 1.7;
        let dx = (time * 0.09 + ph).sin() * 2.2;
        let dy = (time * 0.07 + ph * 1.3).cos() * 1.3;
        let cx = (home_x + dx).clamp(0.0, cols as f32 - 1.0);
        let cy = (home_y + dy).clamp(0.0, rows as f32 - 1.0);
        if matches!(frame.get(cx as usize, cy as usize), Cell::Bare) {
            continue; // never float over bare, undrawn foundation
        }
        let c = comb_point(origin, size, cx, cy);
        creature(&painter, c, size * 0.44, size * 0.32, RING, DRONE);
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

        // A small retinue of attendant workers gathers around the queen like a
        // real court. Each holds a persistent position that eases toward a
        // personal spot in a loose ring about her every frame, so they cluster
        // around her and follow when she walks (no teleporting when she changes
        // direction, no orbiting, no tail). The court is re-seeded on her
        // whenever the viewed hive/frame changes so it never streaks in from a
        // stale spot. Drawn under the queen so she stays on top.
        let key = (hive.pos.0, hive.pos.1, sel);
        if retinue.key != key || retinue.pos.len() != ATTENDANTS {
            retinue.key = key;
            retinue.pos = vec![(qx, qy); ATTENDANTS];
            retinue.last_q = (qx, qy);
            retinue.vel = (0.0, 0.0);
        }
        let dt = ui.input(|i| i.stable_dt).clamp(0.001, 0.1);

        // Track the queen's velocity (frame-space per second), smoothed so a
        // direction change eases the court's trailing bias around rather than
        // flicking it.
        let raw = ((qx - retinue.last_q.0) / dt, (qy - retinue.last_q.1) / dt);
        retinue.last_q = (qx, qy);
        let vs = 1.0 - (-6.0 * dt).exp();
        retinue.vel.0 += (raw.0 - retinue.vel.0) * vs;
        retinue.vel.1 += (raw.1 - retinue.vel.1) * vs;
        let (vx, vy) = retinue.vel;
        let speed = (vx * vx + vy * vy).sqrt();
        let moving = speed > 0.6;
        let (dirx, diry) = if moving { (vx / speed, vy / speed) } else { (0.0, 0.0) };

        for i in 0..ATTENDANTS {
            let fi = i as f32;
            // Each attendant keeps a personal spot in a loose ring around the
            // queen. The angle is fixed per bee (so the court never rotates or
            // orbits) with a faint sway to keep them milling. While she walks
            // the whole ring is nudged a little behind her heading so she leads
            // her court instead of sitting dead-centre — but they stay clustered
            // around her rather than strung out in a tail.
            let ang = fi * (std::f32::consts::TAU / ATTENDANTS as f32) + 0.6;
            let ro = 0.46 + 0.06 * (fi * 1.7).sin();
            let sway = 0.05;
            let rx = ang.cos() * ro + (time * 1.3 + fi * 2.1).sin() * sway;
            let ry = ang.sin() * ro + (time * 1.1 + fi * 3.3).cos() * sway;
            let lead = if moving { 0.4 } else { 0.0 };
            let (tx, ty) = (qx + rx - dirx * lead, qy + ry - diry * lead);
            // Slightly different stiffness per bee so the court jostles as it
            // follows rather than moving as one rigid blob.
            let k = 5.5 - 0.5 * fi;
            let a = 1.0 - (-k * dt).exp();
            let p = &mut retinue.pos[i];
            p.0 += (tx - p.0) * a;
            p.1 += (ty - p.1) * a;
            let vis = edge_fade(p.0, p.1, cols, rows);
            if vis > 0.0 {
                let ac = comb_point(origin, size, p.0, p.1);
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
        retinue.pos.clear();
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
