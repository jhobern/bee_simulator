//! The hive interior: the selected frame's comb, drawn as a hexagonal
//! honeycomb.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, pos2, vec2};

use crate::App;
use crate::sim::interior::{CAPPED_TICKS, Cell, EGG_TICKS, FRAME_COLS, Frame, LARVA_TICKS};
use crate::sim::time::{DAYS_PER_SEASON, TICKS_PER_DAY};
use crate::sim::{Chore, HallJob, Resource, Season};

use super::bee;
use super::hex::{SQRT3, comb_creature_point, offset_center};
use super::overlay;
use super::palette::lerp;
use super::wax;

/// Worker/queen/drone marker colours, matching the terminal theme's hues.
/// A plain worker. Straw rather than lemon: sampled off a photograph of a
/// working frame, the pale bands of a honeybee average about (198, 177, 157) —
/// a warm, barely-saturated fawn. The old near-primary yellow was what made
/// these read as cartoon bees stuck on a photograph of comb, and since most of
/// the crowd are plain workers it set the tone of the whole view.
const BEE: Color32 = Color32::from_rgb(238, 180, 72);
/// The job colours stay well clear of the worker's straw, so the few bees
/// carrying a message or a load still pick out of the crowd at a glance.
const WAGGLE: Color32 = Color32::from_rgb(250, 88, 26);
const NECTAR: Color32 = Color32::from_rgb(240, 138, 40);
/// The queen's own colour: a bright, nearly unbroken amber. She used to be
/// pink, which no bee is — it was a flat disc's only way of saying "this one
/// matters" — and then a deep tawny, which made her the *darkest* bee on the
/// frame and sank her into the wax. In the reference photographs she is the
/// opposite: a long glossy gold back among daughters whose hard dark banding
/// keeps breaking theirs up. So she is barely a different colour from a worker,
/// and what actually picks her out is that her bands are faint enough to leave
/// that gold whole while theirs is cut into stripes.
///
/// She also used to carry a keeper's paint mark. It was drawn at a fixed screen
/// offset from her centre rather than in her own body frame, so it took no
/// notice of which way she was facing: instead of sitting on her thorax it slid
/// around her as she turned, and mostly read as a stray dot floating beside her.
const QUEEN: Color32 = Color32::from_rgb(246, 180, 82);
const DRONE: Color32 = Color32::from_rgb(70, 58, 44);
/// The dark ring drawn behind every creature so it stays legible on any comb.
const RING: Color32 = Color32::from_rgb(24, 18, 8);
/// Most drones ever loafing on one frame, at the high-summer peak.
const DRONE_MAX: u32 = 5;

/// The frame's timber, in hex sizes. The top bar is much the heaviest, because
/// it is the one carrying several kilos of honey; the bottom bar and the side
/// bars are lighter.
const BAR_TOP: f32 = 2.2;
const BAR_BOTTOM: f32 = 1.2;
const BAR_SIDE: f32 = 1.4;

/// The unlit inside of the hive body, seen past the frame.
const HIVE_DARK: Color32 = Color32::from_rgb(26, 21, 15);
/// Height of the strip above the frame that carries its label.
const LABEL_H: f32 = 24.0;

/// A frame-space row is drawn 1.5 hex sizes tall but a column √3 wide, so an
/// offset defined as round *on screen* — the waggle run is the only one left —
/// has to be stretched by this in the row direction. Offsets that come out of
/// the simulation are already in isotropic frame-cell space and must not be.
const ROW_ASPECT: f32 = SQRT3 / 1.5;

/// Draw the currently-selected frame of the current hive as a honeycomb of
/// hexagonal cells, with its living crowd — loafing drones, crawling hall bees
/// (residents milling about plus foragers climbing in from the entrance to
/// stash a load) and the queen — animated over the comb. `sub_tick` (0..1)
/// interpolates that traffic between simulation ticks so it glides smoothly
/// even at low speeds. Fills the given `rect`.
pub fn draw_comb(ui: &mut egui::Ui, app: &App, sub_tick: f32, rect: egui::Rect) {
    let hive = app.current_hive();
    let frame = &hive.frames[hive.selected_frame];
    let cols = FRAME_COLS;
    let rows = frame.rows;

    let resp = ui.allocate_rect(rect, Sense::hover());
    let painter = ui.painter_at(rect);
    let sel = hive.selected_frame;

    // The dark inside of the hive body, behind everything.
    painter.rect_filled(rect, 4.0, HIVE_DARK);

    // A strip at the top for the frame label, then the frame's woodwork, then
    // the comb inside that. A sheet of comb floating in a rounded rectangle is
    // most of what made this look like a diagram rather than like a frame
    // lifted out of a hive, so the bars it is actually built in are drawn too.
    let avail = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 10.0, rect.top() + LABEL_H),
        egui::pos2(rect.right() - 10.0, rect.bottom() - 8.0),
    );

    // Grid extent in "size" units: width ≈ (cols + 0.5) * √3, height ≈ 1.5*rows + 0.5.
    let grid_u = ((cols as f32 + 0.5) * SQRT3, 1.5 * rows as f32 + 0.5);
    // The woodwork is built *around* the comb, not the comb fitted inside the
    // woodwork. Sizing the bars to whatever rectangle the view happened to
    // occupy and then shrinking the comb to fit gave a frame the shape of the
    // window with a thin band of comb adrift in the middle of it: a frame is
    // 40 cells by 14, so it is a good deal wider than it is tall whatever the
    // window is doing. Bar thicknesses are therefore in hex sizes, which also
    // makes them a fixed thickness in *cells* — which is what real timber is.
    let size = (avail.width() / (grid_u.0 + 2.0 * BAR_SIDE))
        .min(avail.height() / (grid_u.1 + BAR_TOP + BAR_BOTTOM))
        .max(2.0);
    let grid_w = grid_u.0 * size;
    let grid_h = grid_u.1 * size;

    // The whole assembly, comb plus timber, centred in the space available.
    let body = egui::Rect::from_center_size(
        avail.center(),
        egui::vec2(
            grid_w + 2.0 * BAR_SIDE * size,
            grid_h + (BAR_TOP + BAR_BOTTOM) * size,
        ),
    );
    let bars = Woodware::around(body, size);
    let combed = bars.comb_rect();
    let origin = egui::pos2(body.left() + BAR_SIDE * size, body.top() + BAR_TOP * size);

    bars.draw(&painter, sel);

    // How dark each cell's wax is, from the cocoons the simulation has recorded
    // in it: the nest goes from gold to near-black as it raises brood, while
    // the honey arch above it stays pale however long it is worked over.
    let stain = stain_map(frame, cols, rows);

    // The whole comb goes into one vertex-coloured mesh: a frame is hundreds of
    // cells and each is several shaded polygons, which is far too much to hand
    // the tessellator as separate shapes every frame.
    let mut mesh = egui::epaint::Mesh::default();

    // Comb is one sheet of wax welded to the bars, not a tray of loose cells.
    // Hexagons tessellate perfectly in the middle of the grid, but at its
    // boundary they leave triangular notches along the top and bottom and a
    // half-cell step down each side, where the odd rows are staggered across;
    // with nothing behind them those read as holes punched through to the dark
    // of the hive body. Each border cell therefore lays down a patch of its own
    // wax first, stretched out to the timber, so the comb meets the frame in
    // solid wax the way a drawn frame does. Only the border needs it, and the
    // patch takes the neighbouring cell's stain, so a dark nest runs to the
    // bars dark and the pale honey arch above it runs to them pale.
    let w = SQRT3 * size;
    for y in 0..rows {
        for x in 0..cols {
            if x > 0 && x + 1 < cols && y > 0 && y + 1 < rows {
                continue;
            }
            let c = offset_center(origin, size, x, y);
            // The half-pixel overlap keeps neighbouring patches from leaving a
            // seam of background between them after rounding.
            let patch = Rect::from_min_max(
                pos2(
                    if x == 0 {
                        combed.left()
                    } else {
                        c.x - w * 0.5 - 0.5
                    },
                    if y == 0 {
                        combed.top()
                    } else {
                        c.y - size - 0.5
                    },
                ),
                pos2(
                    if x + 1 == cols {
                        combed.right()
                    } else {
                        c.x + w * 0.5 + 0.5
                    },
                    if y + 1 == rows {
                        combed.bottom()
                    } else {
                        c.y + size + 0.5
                    },
                ),
            );
            // A shade under the cell itself: the wax between and around the
            // cell mouths lies below their rims and is in their shadow.
            let tone = wax::wax(stain[y * cols + x], wax::cell_seed(sel, x, y));
            mesh.add_colored_rect(patch, tone.gamma_multiply(0.80));
        }
    }

    for y in 0..rows {
        for x in 0..cols {
            // A cell being built, filled or laid keeps its old look until the
            // bee (or, for a new egg, the queen) working it has walked over and
            // settled — mirroring the terminal view — so nothing pops into place.
            let cell = hive.shown_cell(sel, x, y);
            let center = offset_center(origin, size, x, y);
            // The flower this cell's pollen was actually packed from, so the
            // stores read as a record of what the colony has been working.
            // Cured cells take the same hue, darkened by the ferment and the
            // honey glaze over it.
            let raw = crate::pollen::hue(frame.pollen_at(Frame::idx(x, y)), sel, x, y);
            let (pr, pg, pb) = if cell.is_bee_bread() {
                crate::pollen::cured(raw)
            } else {
                raw
            };
            let style = wax::Style {
                stain: stain[y * cols + x],
                seed: wax::cell_seed(sel, x, y),
                pollen: Color32::from_rgb(pr, pg, pb),
                patch: wax::cell_seed(sel, x / 6, y / 4),
            };
            wax::draw_cell(&mut mesh, center, size, cell, &style);
        }
    }
    painter.add(egui::Shape::mesh(mesh));

    // The light inside a hive falls away fast from the one small door, so the
    // frame darkens toward its corners rather than being lit evenly edge to
    // edge like an illustration.
    let mut vig = Vec::new();
    wax::vignette(&mut vig, combed, 0.34);
    painter.extend(vig);

    // The living crowd on this frame, drawn over the comb in the same order the
    // terminal view uses: loafing drones first, then crawling hall bees, then
    // the queen on top. All positions are in frame-space (column, row); a bee
    // resting on a cell sits at that cell's integer coordinates.
    let tick = app.clock.tick;
    let time = tick as f32 + sub_tick;

    // Drones: the fat, dark males loaf on drawn comb through the warm months,
    // most numerous in high summer and gone by winter. Each sits on a cell for
    // a spell, then lumbers a few cells to the next (see `Hive::drone_pos`).
    // Each dot is one whole drone, so the count (rounded like the terminal
    // view's) steps up and down with the season.
    let df = drone_factor(
        app.clock.season(),
        app.clock.day_of_season(),
        DAYS_PER_SEASON,
    );
    let drones = (DRONE_MAX as f32 * df).round() as usize;
    for i in 0..drones {
        if let Some((dx, dy)) = hive.drone_pos(sel, i, time) {
            let c = comb_creature_point(origin, size, dx, dy);
            // Which way he is ambling, taken from where he is about to be.
            let heading = hive
                .drone_pos(sel, i, time + 0.3)
                .map(|(nx, ny)| {
                    let n = comb_creature_point(origin, size, nx, ny);
                    (n.y - c.y).atan2(n.x - c.x)
                })
                .unwrap_or(0.0);
            // A drone spends most of his day sitting still, so his legs only
            // step over the stretches where he actually lumbers somewhere.
            let speed = hive
                .drone_pos(sel, i, time + 0.3)
                .map(|(nx, ny)| ((nx - dx).hypot(ny - dy)) / 0.3)
                .unwrap_or(0.0);
            // Wings folded: he is sitting on the comb, not flying. His gait is
            // paced off the ground he is covering, so his feet stay planted.
            //
            // He is drawn in the same room as his sisters and made the bigger
            // animal by his caste rather than by the room he is given: a drone
            // is 15–17 mm against a worker's 12–15 (Winston 1987 ch. 2), stout,
            // blunt-ended and big-eyed. He used to be drawn *smaller* than a
            // worker, which is the one thing he never is.
            creature(
                &painter,
                c,
                size * 0.95,
                heading,
                time + i as f32,
                1.0,
                Look {
                    gait: time * speed / STRIDE * std::f32::consts::TAU + i as f32,
                    caste: bee::Caste::Drone,
                    ..Look::worker(DRONE).walking(walking(speed))
                },
            );
        }
    }

    // Hall bees crawling over this frame. A waggle dancer runs her figure-eight
    // over its dance-floor cell instead of holding still.
    for b in &hive.hall_bees {
        if b.frame != sel {
            continue;
        }
        // The walk (and its easing, and the pause at the end of it) belongs to
        // the bee, so both front-ends get the same motion from one place.
        let (mut bx, mut by) = b.pos(time);
        let (bx0, by0) = (bx, by);
        // The dance says where the flowers are: the run's angle off vertical is
        // their bearing from the sun, and its length is how far out they lie.
        // Both come out of the sim so the two views dance the same dance.
        let dance = hive.dance(b, &app.clock);
        let mut dance_face = None;
        if let Some(d) = dance {
            let t = tick.saturating_sub(b.depart) as f32 + sub_tick;
            let (dx, dy) = d.offset(t);
            bx += dx;
            // `offset` is isotropic in column widths; a row is `ROW_ASPECT` of
            // one, so the figure-eight keeps its shape on the honeycomb.
            by += dy * ROW_ASPECT;
            // `facing` is clockwise from straight up the comb; the painter
            // wants a screen angle measured from due east.
            dance_face = Some(d.facing(t) - std::f32::consts::FRAC_PI_2);
        }
        // A nurse does not rock back and forth over the brood. She tends a cell
        // — tongue run out into it — holds still over it while she works, then
        // steps across to the next and settles again: a round of short visits
        // broken by long stillness, which is most of what makes a real frame
        // read as busy rather than as a screensaver.
        //
        // Her round is a function of time, not a one-off offset, so that the
        // lookahead driving her legs and her facing sees this movement too.
        //
        // It is also anchored on the cell she arrived at and starts from rest
        // there: her first cell is her arrival spot and her first step is a
        // whole visit away. Switched on at the instant she arrived instead, the
        // offset appeared out of nothing and she snapped across the comb the
        // moment she stopped walking.
        //
        // Each bee then waits out her own delay before beginning, and keeps her
        // own period. Opening the hive settles the whole crowd on a single
        // tick, so without that they tend and step in unison.
        let tending = matches!(b.chore, Chore::Nurse | Chore::Clean);
        let seed = bee_seed(b);
        let period = VISIT_TICKS * (0.7 + ((seed >> 16) % 256) as f32 / 256.0 * 0.8);
        let delay = (seed >> 40) as f32 / (1u64 << 24) as f32 * period;
        // The round, and which cell of it she is on. The cell number is wanted
        // separately because while she is stood over a cell working she is not
        // moving at all, and a bee that is not moving still has to be facing
        // somewhere sensible.
        let visit = |t: f32| -> ((f32, f32), f32, u64) {
            if !tending {
                return ((0.0, 0.0), 0.0, 0);
            }
            let held = t - b.arrive as f32 - delay;
            if held <= 0.0 {
                return ((0.0, 0.0), 0.0, 0);
            }
            let n = (held / period).floor();
            let (step, dip) = visit_phase(held / period - n);
            if !matches!(b.chore, Chore::Nurse) {
                return ((0.0, 0.0), dip, n as u64);
            }
            let (px, py) = cell_offset(seed, n as u64);
            let (qx, qy) = cell_offset(seed, n as u64 + 1);
            (
                (px + (qx - px) * step, py + (qy - py) * step),
                dip,
                n as u64,
            )
        };
        let ((ox, oy), dip, visit_n) = visit(time);
        bx += ox;
        by += oy;
        // She works the cell with her tongue. Everything else about her stays
        // exactly as it is for every other bee on the comb: tilting or
        // shortening her to suggest a bee head-down in a cell reads as a
        // deformed bee, not a working one.
        let tongue = dip;
        // Where she will be shortly, drawn position and all. A bee has to face
        // the way she is actually travelling on screen, which is not always the
        // way the sim is walking her: her round of cells moves her too, and
        // facing her along the sim's leg had her stepping sideways and
        // backwards across the comb.
        const LOOK: f32 = 0.3;
        let (ax, ay) = b.pos(time + LOOK);
        let ((ox2, oy2), _, _) = visit(time + LOOK);
        let (vx, vy) = (ax + ox2 - bx, ay + oy2 - by);
        let covered = vx.hypot(vy);
        // Bees down in the entrance approach or up the stack are not on this
        // comb. Rather than cutting them off at the frame's bounds — which left
        // them walking a clear half-cell out past the edge of the comb, over
        // bare hive, before blinking out — they fade as they reach the edge,
        // the same way the queen does when she slips round a bar.
        let vis = edge_fade(bx, by, cols, rows);
        if vis <= 0.0 {
            continue;
        }
        // What the bee is doing, shown on the bee. A pollen forager now carries
        // visible loads in her baskets rather than being painted orange all
        // over, which is both what a laden bee actually looks like and a good
        // deal easier to read than a colour swap. A full honey crop swells and
        // warms the abdomen a little. Dancing has no still appearance at all,
        // so that one keeps its colour.
        //
        // The load is read off the bee, not off her errand, so the couriers who
        // actually fill a cell wear their baskets too — and nobody sets down a
        // load into a cell that then stays empty.
        let (body, pollen) = match (b.job, b.load) {
            (HallJob::Dancing { .. }, _) => (WAGGLE, 0.0),
            (_, Some(Resource::Pollen)) => (BEE, 1.0),
            (_, Some(_)) => (NECTAR, 0.0),
            _ => (BEE, 0.0),
        };
        // Wings are folded on the comb — except by the fanners standing at the
        // door driving air through the nest, and by a dancer, whose whole
        // signal is a vibrating body.
        let wing = match b.job {
            HallJob::Dancing { .. } => 0.55,
            HallJob::Resident if b.chore.fanning() => 1.0,
            _ => 0.0,
        };
        let c = comb_creature_point(origin, size, bx, by);
        creature(
            &painter,
            c,
            size * 0.95,
            dance_face.unwrap_or_else(|| {
                // Standing still she keeps the heading she came in on rather
                // than snapping round to face east.
                screen_heading(if covered > 1e-3 {
                    vy.atan2(vx)
                } else if visit_n > 0 {
                    // Stood over a cell, working it. She keeps the way she
                    // walked onto it — head over the cell, tail out — rather
                    // than reverting to the heading of the leg that brought her
                    // to this patch, which may be minutes old and point
                    // anywhere. That reversion is what made a nurse look like
                    // she was stepping sideways between cells.
                    let (px, py) = cell_offset(seed, visit_n - 1);
                    let (qx, qy) = cell_offset(seed, visit_n);
                    (qy - py).atan2(qx - px)
                } else {
                    b.heading
                })
            }),
            time + (b.depart % 64) as f32,
            vis,
            Look {
                pollen,
                // A courier's baskets are the colour of whatever the colony is
                // packing today, which is the last flower it filed a load
                // under. No bee walking the comb carries a record of her own
                // trip, so this is the best the view can honestly say.
                pollen_color: super::pollen_tint(match hive.last_pollen {
                    Some(crate::pollen::Source::Flower(sp)) => Some(sp),
                    _ => None,
                }),
                wing,
                tongue,
                // One step per stride of ground actually covered, measured
                // along the leg she is walking, so her feet stay planted.
                gait: ((bx0 - b.from.0).hypot(by0 - b.from.1) + ox.hypot(oy)) / STRIDE
                    * std::f32::consts::TAU
                    + (b.depart % 16) as f32,
                // Read from where she actually is a moment later, so the easing
                // into and out of each leg — and the pause at the end of it —
                // show in her step rather than having to be guessed at from the
                // leg's length.
                walk: walking(covered / 0.3),
                ..Look::worker(body)
            },
        );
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
        // Her court is drawn with the rest of the crowd, not here: the bees
        // attending her are ordinary hall bees holding `Chore::Attend`, so they
        // walk into the court and walk out of it like any other bee.
        let vis = edge_fade(qx, qy, cols, rows);
        if vis > 0.0 {
            let c = comb_creature_point(origin, size, qx, qy);
            // A queen is not a different colour from her daughters — she is a
            // longer one. The old pink body dates from when every bee on this
            // comb was a flat disc and colour was the only thing a disc had;
            // now that she is drawn as an animal, her shape says it instead.
            let heading = hive
                .queen_anim
                .at(time + 0.3)
                .filter(|&(qf, _)| qf == sel)
                .map(|(_, (nx, ny))| {
                    let n = comb_creature_point(origin, size, nx, ny);
                    (n.y - c.y).atan2(n.x - c.x)
                })
                .unwrap_or(0.0);
            let speed = hive
                .queen_anim
                .at(time + 0.3)
                .filter(|&(qf, _)| qf == sel)
                .map(|(_, (nx, ny))| (nx - qx).hypot(ny - qy) / 0.3)
                .unwrap_or(0.0);
            creature(
                &painter,
                c,
                // The same room as her daughters: her thorax is a worker's and
                // so are her wings, and every bit of her extra size is abdomen,
                // which the caste adds behind her waist.
                size * 0.95,
                heading,
                time,
                vis,
                Look {
                    // Half again a worker's length — 18–20 mm against 12–15
                    // (Winston 1987 ch. 2) — which is what she really is, and
                    // what her worker-sized wings then fail to cover. She was
                    // drawn at 1.9 on the theory that a real queen is "nearly
                    // twice" her daughters' length; she is not.
                    caste: bee::Caste::Queen,
                    gait: time * speed / STRIDE * std::f32::consts::TAU,
                    ..Look::worker(QUEEN).walking(walking(speed))
                },
            );
        }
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
            overlay::info_box(
                &painter,
                p,
                rect,
                &cell_info(col, row, hive.shown_cell(hive.selected_frame, col, row)),
            );
        }
    }
}

/// Draw a bee, drone or queen on the comb: the same insect the forage scene and
/// the yard draw, wearing this view's job colour on its bands.
///
/// The comb used to show its crowd as plain coloured discs. The colour is doing
/// real work — it says what each bee is carrying or doing — so it is kept, but
/// it is now worn by an animal rather than by a dot. `r` is the radius of room
/// the creature has, and `vis` fades it out as it walks off the frame's edge.
#[allow(clippy::too_many_arguments)]
/// How hard a bee at `cells` cells per tick should be working her legs. A brisk
/// crawl across the comb is about a third of a cell a tick; anything at or past
/// that walks flat out, and a bee holding still does not step at all.
fn walking(cells: f32) -> f32 {
    (cells / 0.33).clamp(0.0, 1.0)
}

/// A stable per-bee number. The crowd is spawned on a single tick when the
/// hive is opened, so `depart` and `arrive` are identical across all of it and
/// neither can tell two bees apart — where she is standing and how long she
/// means to stay can. Without this the whole frame worked its cells in
/// lockstep, which is the one thing a hive never does.
fn bee_seed(b: &crate::sim::hive::HallBee) -> u64 {
    let x = (b.to.0 * 64.0) as i64 as u64;
    let y = (b.to.1 * 64.0) as i64 as u64;
    (x.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ y.wrapping_mul(0xC2B2_AE3D_27D4_EB4F))
        .wrapping_add(b.until.wrapping_mul(0x1656_67B1_9E37_79F9))
        .wrapping_mul(0x2545_F491_4F6C_DD1D)
}

/// Ticks a nurse spends on one cell before moving on to the next.
/// Real nurses visit a larva well over a thousand times a day, so these are
/// short calls rather than shifts.
const VISIT_TICKS: f32 = 24.0;

/// How far a bee advances her step cycle per cell-width of ground covered.
/// Pinning the gait to distance rather than to the clock is what stops her
/// feet slipping: paddled at a fixed rate they cannot keep up with a body
/// crossing the comb, and the animal reads as skating.
const STRIDE: f32 = 0.2;

/// One cell-visit, as a fraction `u` through it, resolved into how far she has
/// stepped across to the new cell (0..1) and how far her tongue is run out into
/// it (0..1). The shape is deliberately lopsided — step across, run the tongue
/// out, a long hold while she actually does the work, then a brisk withdrawal.
/// A symmetric wave has her forever in motion and never once at rest, which is
/// the single thing that made these read as bobbing rather than working.
fn visit_phase(u: f32) -> (f32, f32) {
    // She *walks* to the next cell. At 0.16 the move was a dart: over almost
    // the whole cycle she stood still, so the lookahead that gives her a facing
    // saw no motion at all and fell back on the sim's walking heading, which by
    // then pointed wherever she had come from.
    const STEP: f32 = 0.42;
    const DOWN: f32 = 0.56;
    const UP: f32 = 0.88;
    let ease = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let step = ease(u / STEP);
    let dip = if u < DOWN {
        ease((u - STEP) / (DOWN - STEP))
    } else if u < UP {
        1.0
    } else {
        1.0 - ease((u - UP) / (1.0 - UP))
    };
    (step, dip)
}

/// Where the `n`th cell of a bee's little round lies, as an offset in comb
/// cells from the spot she settled on. She works the cells about her rather
/// than wandering off, so these stay within a cell or so.
///
/// The round *starts* where she arrived, so that taking up a chore moves her
/// nowhere at all and she only ever steps off under her own power.
fn cell_offset(seed: u64, n: u64) -> (f32, f32) {
    if n == 0 {
        return (0.0, 0.0);
    }
    // She works her way *round* the patch rather than darting about inside it.
    // Picking each cell at an unrelated angle from her anchor meant every visit
    // roughly reversed the last, so a nurse shuffled back and forth across one
    // spot — and since those darts run across whatever line she last walked in
    // on, the whole brood nest read as bees sliding sideways to the way they
    // faced. Advancing the angle by a steady step instead means each move
    // carries her on in nearly the direction she was already going, and she
    // circles her patch of brood the way a real nurse does.
    let base = ((seed >> 7) % 4096) as f32 / 4096.0 * std::f32::consts::TAU;
    let turn = 0.85 + ((seed >> 29) % 256) as f32 / 256.0 * 0.7;
    let a = base + n as f32 * turn;
    let h = (seed ^ n.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x2545_F491_4F6C_DD1D);
    let r = 0.5 + ((h >> 33) % 256) as f32 / 256.0 * 0.35;
    (a.cos() * r, a.sin() * r)
}

/// What a particular bee on the comb looks like, as opposed to where she is.
/// Grouped because the list had grown long enough that the call sites were a
/// row of bare numbers whose meaning depended entirely on counting positions.
#[derive(Clone, Copy)]
struct Look {
    body: Color32,
    /// 0 when she is empty, 1 with full baskets.
    pollen: f32,
    /// 0 for wings folded on the comb, 1 for a full beat.
    wing: f32,
    /// 0 standing still, 1 walking flat out.
    walk: f32,
    /// Where she is in her step cycle, in radians — paced off ground covered,
    /// not off the clock, so her feet stay planted instead of skating.
    gait: f32,
    /// How far her proboscis is run out, 0 folded to 1 fully extended.
    tongue: f32,
    /// Which caste she is, which is what sets her proportions.
    caste: bee::Caste,
    /// What colour her pollen load is, if she is carrying one.
    pollen_color: Color32,
}

impl Look {
    fn worker(body: Color32) -> Self {
        Self {
            body,
            pollen: 0.0,
            wing: 0.0,
            walk: 0.0,
            gait: 0.0,
            tongue: 0.0,
            caste: bee::Caste::Worker,
            pollen_color: bee::POLLEN_UNKNOWN,
        }
    }
    fn walking(self, walk: f32) -> Self {
        Self { walk, ..self }
    }
}

fn creature(
    painter: &egui::Painter,
    c: Pos2,
    r: f32,
    heading: f32,
    beat: f32,
    vis: f32,
    look: Look,
) {
    let Look {
        body,
        pollen,
        wing,
        walk,
        gait,
        tongue,
        caste,
        pollen_color,
    } = look;
    // A bee standing on comb casts a shadow on it. Without one the crowd floats
    // over the wax instead of standing on it, which is exactly the complaint
    // that the shaded comb would otherwise make worse: the better the surface
    // underneath looks, the more obviously anything not touching it is pasted
    // on. The light is the comb's own, so the shadow falls the same way.
    let mut shadow = Vec::new();
    super::wax::bee_shadow(&mut shadow, c, r * 0.58, vis);
    painter.extend(shadow);
    // Inside the hive there is no sun to model by, so a surface is simply
    // darkened by how far it is turned away from the viewer.
    // There is barely any shading to do: these bees are a few pixels across and
    // their colour is information, so it is kept close to full strength.
    let lit = |col: Color32, n: f32| {
        super::palette::lerp(RING, col, 0.74 + 0.26 * n.clamp(0.0, 1.0)).gamma_multiply(vis)
    };
    bee::draw(
        painter,
        c,
        bee::scale_for(r.max(2.6)),
        &bee::Bee {
            lit: &lit,
            light: 0.8,
            key_side: 0.0,
            pose: bee::Pose::Top { heading },
            beat,
            pollen,
            pollen_color,
            walk,
            gait,
            tongue,
            wing,
            coat: bee::Coat::banded(body),
            caste,
        },
    );
}

/// A frame-space heading as it looks on screen. The sim works in plain comb
/// cells, where a row and a column count the same; the drawn honeycomb has its
/// own aspect (a row is 1.5 hex sizes tall, a column √3 wide), so a bee's
/// heading has to be carried across or she walks visibly askew to the way she
/// is pointing.
fn screen_heading(h: f32) -> f32 {
    (h.sin() * 1.5).atan2(h.cos() * SQRT3)
}

/// How visible a creature at frame-space `(x, y)` is: fully opaque over the
/// comb, fading to nothing half a cell past its edge (where the queen slips
/// round a bar onto another frame face).
fn edge_fade(x: f32, y: f32, cols: usize, rows: usize) -> f32 {
    // Cells run from centre `0` to centre `cols - 1`, so the comb's actual edge
    // is half a cell beyond the last of them. The fade used to begin there and
    // finish half a cell further out again, which meant a bee leaving the frame
    // walked a clear cell past the last cell centre — out over bare hive, on
    // nothing — while she dimmed. It now runs from the last cell she could
    // stand on to the edge of the comb itself, so she is gone by the time she
    // runs out of honeycomb to be gone from.
    let out_x = (-x).max(x - (cols as f32 - 1.0)).max(0.0);
    let out_y = (-y).max(y - (rows as f32 - 1.0)).max(0.0);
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

/// The timber the comb is built in: a thick top bar whose lugs rest on the
/// box's rebate, two narrow side bars and a thin bottom bar.
///
/// Comb is not a sheet hanging in space. Drawing it floating inside a rounded
/// rectangle was a large part of why this view read as a diagram of a frame
/// rather than as a frame lifted out of a hive and held up to the light, and
/// the woodwork costs four rectangles to put back.
struct Woodware {
    body: Rect,
    top: f32,
    bottom: f32,
    side: f32,
}

/// Freshly planed pine.
const WOOD: Color32 = Color32::from_rgb(172, 138, 95);
/// The darker lines of the grain.
const WOOD_GRAIN: Color32 = Color32::from_rgb(116, 86, 52);
/// Propolis: the bees gum every join and every inside edge of the woodwork with
/// it, so a frame that has been in a hive is dark exactly where they walk.
const PROPOLIS: Color32 = Color32::from_rgb(92, 58, 26);

impl Woodware {
    /// Build the bars around a comb drawn at hex size `size`.
    ///
    /// The timber is measured in hex sizes rather than in a share of the space
    /// available, so it stays a constant thickness relative to the cells — a
    /// real frame's bars do not get heavier because you stood further back.
    fn around(body: Rect, size: f32) -> Self {
        Self {
            body,
            top: BAR_TOP * size,
            bottom: BAR_BOTTOM * size,
            side: BAR_SIDE * size,
        }
    }

    /// The opening in the woodwork that the comb is drawn in.
    fn comb_rect(&self) -> Rect {
        Rect::from_min_max(
            pos2(self.body.left() + self.side, self.body.top() + self.top),
            pos2(
                self.body.right() - self.side,
                self.body.bottom() - self.bottom,
            ),
        )
    }

    fn draw(&self, painter: &egui::Painter, fi: usize) {
        let b = self.body;
        let inner = self.comb_rect();
        // Lugs: the top bar runs past the side bars at both ends and sits on
        // the rebate in the box. They are what you actually take hold of.
        let lug = (self.side * 0.9).min(9.0);
        bar(
            painter,
            Rect::from_min_max(
                pos2(b.left() - lug, b.top() + self.top * 0.22),
                pos2(b.right() + lug, b.top() + self.top * 0.86),
            ),
            true,
            fi as u32 * 7 + 3,
        );
        bar(
            painter,
            Rect::from_min_max(b.left_top(), pos2(b.right(), inner.top())),
            true,
            fi as u32 * 7,
        );
        bar(
            painter,
            Rect::from_min_max(pos2(b.left(), inner.bottom()), b.right_bottom()),
            true,
            fi as u32 * 7 + 1,
        );
        bar(
            painter,
            Rect::from_min_max(
                pos2(b.left(), inner.top()),
                pos2(inner.left(), inner.bottom()),
            ),
            false,
            fi as u32 * 7 + 2,
        );
        bar(
            painter,
            Rect::from_min_max(
                pos2(inner.right(), inner.top()),
                pos2(b.right(), inner.bottom()),
            ),
            false,
            fi as u32 * 7 + 4,
        );

        // Where the comb meets the timber it is welded on with propolis and
        // falls into the bars' shadow.
        painter.rect_stroke(
            inner.expand(1.0),
            0.0,
            Stroke::new(2.0, Color32::from_rgba_unmultiplied(16, 10, 2, 120)),
            egui::StrokeKind::Outside,
        );
    }
}

/// One piece of the frame's timber, with its grain running `along_x` (the top
/// and bottom bars) or down it (the side bars), lit from the same direction as
/// the comb and gummed with propolis along the edge the bees walk.
fn bar(painter: &egui::Painter, r: Rect, along_x: bool, seed: u32) {
    if r.width() < 1.0 || r.height() < 1.0 {
        return;
    }
    let hash = |n: u32| {
        let h = (seed ^ n.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x85EB_CA6B);
        ((h ^ (h >> 13)) >> 8) as f32 / (1u32 << 24) as f32
    };
    painter.rect_filled(r, 0.0, lerp(WOOD, PROPOLIS, 0.10 + hash(0) * 0.14));

    // Grain: a few darker streaks running the length of the timber.
    let across = if along_x { r.height() } else { r.width() };
    let lines = ((across / 3.0) as usize).clamp(2, 5);
    for i in 0..lines {
        let f = (i as f32 + 0.35 + hash(i as u32 + 1) * 0.5) / lines as f32;
        let w = 0.7 + hash(i as u32 + 20) * 0.9;
        let col = WOOD_GRAIN.gamma_multiply(0.25 + hash(i as u32 + 40) * 0.3);
        let (a, b) = if along_x {
            let y = r.top() + across * f;
            (pos2(r.left(), y), pos2(r.right(), y))
        } else {
            let x = r.left() + across * f;
            (pos2(x, r.top()), pos2(x, r.bottom()))
        };
        painter.line_segment([a, b], Stroke::new(w, col));
    }

    // A lit edge on the side turned toward the light, and the shadow the bar
    // throws on the one turned away, so the timber has a thickness to it.
    let lit = Color32::from_rgba_unmultiplied(255, 240, 212, 60);
    let dark = Color32::from_rgba_unmultiplied(12, 8, 2, 90);
    painter.line_segment([r.left_top(), r.right_top()], Stroke::new(1.2, lit));
    painter.line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0, lit));
    painter.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.2, dark));
    painter.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, dark));
}

/// How dark the wax is across a frame, cell by cell, in 0..=1.
///
/// Comb darkens from what has been *raised* in it, not from being walked on.
/// Every grub spins a cocoon before it pupates and leaves it glued in the cell
/// when it emerges, so each brood cycle adds another lining of silk; comb that
/// has only ever held honey stays the pale gold it was drawn in however long
/// the colony tramps over it. The count is kept per cell by the simulation, so
/// this is a reading of real history rather than a guess: a nest stays dark
/// through a broodless winter, and the honey arch above it stays pale through
/// a heavy flow.
///
/// The curve is a fixed fraction darker per cocoon, which is what layering
/// translucent skins actually does. A silk lining is very thin, so the fraction
/// has to be small: at roughly ten cycles a year this leaves a first-season
/// nest barely off fresh gold, reaches a settled tobacco at three years, and
/// only approaches the near-black of comb due for rotation after five or six.
/// That is the pace of the real thing, and it is slow enough that the colour of
/// a frame tells the player something about its age rather than just tracking
/// whether the queen is currently laying in it.
fn stain_map(frame: &Frame, cols: usize, rows: usize) -> Vec<f32> {
    let v: Vec<f32> = (0..frame.cells.len())
        .map(|ci| 1.0 - 0.97_f32.powi(frame.cocoons_at(ci) as i32))
        .collect();
    // One gentle pass, only to take the edge off single-cell speckle where a
    // cell has been skipped; the nest's shape comes from the counts themselves.
    blur(&v, cols, rows, 1)
}

/// A separable box blur of radius `r` over a `cols` × `rows` grid, clamping at
/// the edges so the margins are not dragged toward zero.
fn blur(src: &[f32], cols: usize, rows: usize, r: usize) -> Vec<f32> {
    let at = |v: &[f32], x: isize, y: isize| {
        let x = x.clamp(0, cols as isize - 1) as usize;
        let y = y.clamp(0, rows as isize - 1) as usize;
        v[y * cols + x]
    };
    let n = (2 * r + 1) as f32;
    let mut h = vec![0.0; src.len()];
    for y in 0..rows {
        for x in 0..cols {
            let s: f32 = (-(r as isize)..=r as isize)
                .map(|d| at(src, x as isize + d, y as isize))
                .sum();
            h[y * cols + x] = s / n;
        }
    }
    let mut out = vec![0.0; src.len()];
    for y in 0..rows {
        for x in 0..cols {
            let s: f32 = (-(r as isize)..=r as isize)
                .map(|d| at(&h, x as isize, y as isize + d))
                .sum();
            out[y * cols + x] = s / n;
        }
    }
    out
}

/// The lines shown in the hover inspection panel for comb cell `(x, y)`.
fn cell_info(x: usize, y: usize, cell: Cell) -> Vec<String> {
    // Each store is measured against its own cell capacity: a pollen cell
    // holds several times what a cell of open nectar does.
    let pct = |c: Cell| (c.fill_frac() * 100.0).clamp(0.0, 100.0);
    let line = match cell {
        Cell::Bare => "Bare wax".to_string(),
        Cell::Comb => "Drawn comb".to_string(),
        Cell::Honey(_) => format!("Ripe honey · {:.0}% full", pct(cell)),
        Cell::CappedHoney(_) => format!("Capped honey · {:.0}% full", pct(cell)),
        Cell::Nectar(_) => format!("Nectar · {:.0}% full", pct(cell)),
        Cell::Pollen(_) => format!("Raw pollen · {:.0}% packed", pct(cell)),
        Cell::BeeBread(_) => format!("Bee bread · {:.0}% packed", pct(cell)),
        Cell::Syrup(_) => format!("Fed syrup · {:.0}% full", pct(cell)),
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
