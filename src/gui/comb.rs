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
/// A plain worker: warm amber.
///
/// Sampled off a photograph of a working frame, the pale bands of a honeybee
/// average about (198, 177, 157) — a warm, barely-saturated fawn. That is the
/// colour of a bee filling the eye; it is *not* the colour that reads as one at
/// comb scale, where she is a few pixels across, sitting on wax that is itself
/// a warm mid-brown. Laid on that, the sampled fawn has almost no contrast with
/// the comb and the crowd disappears into it, so the drawn worker keeps the
/// photograph's hue and lifts its value and saturation until she stands off the
/// wax. What is deliberately not done is the near-primary yellow this replaced,
/// which is what made these read as cartoon bees stuck on a photograph of comb,
/// and since most of the crowd are plain workers it set the tone of the whole
/// view.
const BEE: Color32 = Color32::from_rgb(238, 180, 72);
/// The job colours stay well clear of the worker's amber, so the few bees
/// carrying a message or a load still pick out of the crowd at a glance.
const WAGGLE: Color32 = Color32::from_rgb(250, 88, 26);
const NECTAR: Color32 = Color32::from_rgb(240, 138, 40);
/// The queen's own colour, which is not a job colour at all: it is the colour
/// she *is*. [`super::bee::Coat::QUEEN`] holds it, along with the race it is
/// taken from and the measurements against her daughters and against the wax.
///
/// She used to be pink, which no bee is — it was a flat disc's only way of
/// saying "this one matters" — and then a deep tawny, which made her the
/// *darkest* bee on the frame and sank her into the wax. Then she was a near
/// worker's amber (246, 180, 82), on the argument that what picks a queen out
/// of a frame is her unbroken back rather than her hue. That mechanism is
/// real and is still here — her bands are faint where her daughters' are hard
/// — but it was carrying the whole load on its own, and ΔE₀₀ 3.05 from a
/// worker (1.05 to a deuteranope) is not a difference. The owner, looking at
/// the comb, said she had been made to look like a long bee, and she had.
///
/// She is now a *ligustica* queen's real colouring: a bare chestnut abdomen
/// with a sheen on it under a pale furry thorax, ΔE₀₀ 18.0 from a worker and
/// no closer than 10.5 to any comb surface she stands on.
///
/// The first attempt at that was too saturated — 0.851 where the owner's
/// reference photograph of a real queen averages 0.587 — and he read it as
/// red. The chroma is now the photograph's, which cost 23.9 → 18.0 against a
/// worker and bought back the accuracy; what it nearly cost was the wax,
/// since a less saturated orange is a browner one. See
/// [`super::bee::Coat::QUEEN`] for the sweep that settled it.
///
/// She does not carry a keeper's paint mark. One was tried: it was drawn at a
/// fixed screen offset from her centre rather than in her own body frame, so
/// it took no notice of which way she was facing — instead of sitting on her
/// thorax it slid around her as she turned, and mostly read as a stray dot
/// floating beside her. If it comes back it belongs in her body frame.
const QUEEN: Color32 = bee::Caste::Queen.coat().band;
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
    let tick = app.clock.tick;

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

    // The comb itself is built once per *change*, not once per frame. See
    // [`CombKey`] for what counts as a change and [`build_comb_mesh`] for what
    // is in the mesh.
    let key = CombKey::of(hive, sel, tick, origin, size, combed);
    let mut cache: CombCache =
        ui.data_mut(|d| std::mem::take(d.get_temp_mut_or_default(comb_cache_id())));
    let mesh = cache.get_or_build(
        &key,
        || build_comb_mesh(hive, sel, tick, origin, size, combed),
        super::cache::mesh_digest,
    );
    ui.data_mut(|d| d.insert_temp(comb_cache_id(), cache));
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
    // Ticks since the game began, plus the renderer's fraction of the current
    // one, kept in `f64`. See [`beat_phase`] for why it cannot be `f32`.
    let time = tick as f64 + sub_tick as f64;

    // The whole crowd goes into one mesh, emitted once the last of them has
    // been placed. See [`Swarm`].
    let mut swarm = Swarm::new(painter.ctx());

    // Which way each of them was facing last frame, so none of them can change
    // orientation in one. See [`Facings`].
    let mut facings: Facings =
        ui.data_mut(|d| std::mem::take(d.get_temp_mut_or_default(comb_facings_id())));
    facings.open((app.sel_apiary, app.sel_hive, sel), time);
    let dt = facings.dt;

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
        // Where he is and where he is about to be, in one ask: the step ahead
        // gives both his heading and his gait, and working it out separately
        // for each searched the frame for his loafing spot all over again.
        if let Some(m) = hive.drone_motion(sel, i, time, LOOK) {
            let (dx, dy) = m.at;
            let c = comb_creature_point(origin, size, dx, dy);
            // Which way he is ambling, taken from where he is about to be.
            //
            // Parked, that is nothing but his fidget: the two slow waves he
            // shifts his weight on move him about 2e-3 of a cell over the
            // `LOOK` window, so below `STILL` the direction read off him is
            // noise and he keeps the heading he already had rather than
            // slowly windmilling round on it.
            let step = (m.next.0 - dx, m.next.1 - dy);
            let covered = step.0.hypot(step.1);
            let want = screen_heading(step.1.atan2(step.0));
            let heading = face(
                facings.drone(i),
                dt,
                m.at,
                (covered > STILL).then_some(want),
                want,
            );
            // A drone spends most of his day sitting still, so his legs only
            // step over the stretches where he actually lumbers somewhere.
            let speed = m.speed();
            // Wings folded: he is sitting on the comb, not flying. His gait is
            // paced off the ground he is covering, so his feet stay planted.
            //
            // He is drawn in the same room as his sisters and made the bigger
            // animal by his caste rather than by the room he is given: a drone
            // is 15–17 mm against a worker's 12–15 (Winston 1987 ch. 2), stout,
            // blunt-ended and big-eyed. He used to be drawn *smaller* than a
            // worker, which is the one thing he never is.
            creature(
                &mut swarm,
                c,
                size * 0.95,
                heading,
                beat_phase(time + i as f64),
                1.0,
                Look {
                    gait: gait_phase(time * speed as f64 / STRIDE as f64 * TAU64 + i as f64),
                    caste: bee::Caste::Drone,
                    ..Look::worker(DRONE).walking(walking(speed))
                },
            );
        }
    }

    // Hall bees crawling over this frame. A waggle dancer runs her figure-eight
    // over its dance-floor cell instead of holding still.
    for (bi, b) in hive.hall_bees.iter().enumerate() {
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
        let visit = |t: f64| -> ((f32, f32), f32, u64) {
            if !tending {
                return ((0.0, 0.0), 0.0, 0);
            }
            let held = t - b.arrive as f64 - delay as f64;
            if held <= 0.0 {
                return ((0.0, 0.0), 0.0, 0);
            }
            // Which visit she is on, and how far through it — worked out in
            // `f64` so that the round she is a thousand ticks into still
            // advances by the sub-tick the renderer handed in.
            let n = (held / period as f64).floor();
            let (step, dip) = visit_phase((held / period as f64 - n) as f32);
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
        let (ax, ay) = b.pos(time + LOOK);
        let ((ox2, oy2), _, _) = visit(time + LOOK);
        let (vx, vy) = (ax + ox2 - bx, ay + oy2 - by);
        let covered = vx.hypot(vy);
        // Bees down in the entrance approach or up the stack are not on this
        // comb. Rather than cutting them off at the frame's bounds — which left
        // them walking a clear half-cell out past the edge of the comb, over
        // bare hive, before blinking out — they fade as they reach the edge,
        // the same way the queen does when she slips round a bar.
        //
        // A dancer is judged on her dance floor rather than on where her run
        // has carried her: she is not leaving the comb, she is working a spot
        // on it. The sim keeps her anchor clear of the edges so the dance fits,
        // but a frame with comb only along its bottom can still snap her low,
        // and a dancer who dims out mid-waggle and returns on the loop looks
        // far worse than one whose run overhangs the bar a little.
        let vis = if dance.is_some() {
            edge_fade(bx0, by0, cols, rows)
        } else {
            edge_fade(bx, by, cols, rows)
        };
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
        // Where she is *trying* to face, which is not the same thing as where
        // she is drawn facing: three different formulae answer this depending
        // on what she is doing, and she turns toward whichever of them is
        // currently speaking rather than being handed its answer outright.
        // See [`face`].
        let want = dance_face.unwrap_or_else(|| {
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
        });
        let heading = face(facings.bee(bi), dt, (bx, by), Some(want), want);
        creature(
            &mut swarm,
            c,
            size * 0.95,
            heading,
            beat_phase(time + (b.depart % 64) as f64),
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
                gait: gait_phase(
                    (((bx0 - b.from.0).hypot(by0 - b.from.1) + ox.hypot(oy)) / STRIDE) as f64
                        * TAU64
                        + (b.depart % 16) as f64,
                ),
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
            //
            // Which way she is walking, and how fast, out of one lookahead.
            // Hers used to fall back on `0.0` — due east — whenever the look
            // ahead landed on another frame face, and `atan2(0, 0)` is `0.0`
            // as well, so a queen merely *standing still* was pointed east
            // too. Her daughters were given the fix for this and she was not,
            // which is why it was the queen the owner saw flipping her whole
            // body round in a single frame. She now does what they do:
            // nothing to read means she keeps the heading she already had,
            // and a queen who has only just come into view takes the sim's own
            // idle stroll heading rather than a compass point.
            let step = hive
                .queen_anim
                .at(time + LOOK)
                .filter(|&(qf, _)| qf == sel)
                .map_or((0.0, 0.0), |(_, (nx, ny))| (nx - qx, ny - qy));
            let covered = step.0.hypot(step.1);
            let speed = covered / LOOK as f32;
            let heading = face(
                &mut facings.queen,
                dt,
                (qx, qy),
                (covered > STILL).then(|| screen_heading(step.1.atan2(step.0))),
                screen_heading(hive.queen_anim.heading),
            );
            creature(
                &mut swarm,
                c,
                // The same room as her daughters: her thorax is a worker's and
                // so are her wings, and every bit of her extra size is abdomen,
                // which the caste adds behind her waist.
                size * 0.95,
                heading,
                beat_phase(time),
                vis,
                Look {
                    // Half again a worker's length — 18–20 mm against 12–15
                    // (Winston 1987 ch. 2) — which is what she really is, and
                    // what her worker-sized wings then fail to cover. She was
                    // drawn at 1.9 on the theory that a real queen is "nearly
                    // twice" her daughters' length; she is not.
                    caste: bee::Caste::Queen,
                    gait: gait_phase(time * speed as f64 / STRIDE as f64 * TAU64),
                    ..Look::worker(QUEEN).walking(walking(speed))
                },
            );
        }
    }

    // The crowd, over the comb and under everything written on top of it, which
    // is where its shapes stood before they were gathered up.
    swarm.emit(&painter);
    ui.data_mut(|d| d.insert_temp(comb_facings_id(), facings));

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
    if let Some(p) = resp.hover_pos()
        && let Some((col, row)) = pick_cell(origin, size, cols, rows, p)
    {
        overlay::info_box(
            &painter,
            p,
            rect,
            &cell_info(
                frame,
                col,
                row,
                hive.shown_cell(hive.selected_frame, col, row, tick),
            ),
        );
    }
}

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

/// One full turn, in `f64` — the width every animation phase here is folded
/// back into before it is narrowed to `f32` for the drawing.
const TAU64: f64 = std::f64::consts::TAU;

/// One wing-beat, in ticks. [`bee::draw`] beats the wings at `sin(beat · 26)`,
/// so a beat comes round every `τ/26` of a tick.
const BEAT_TICKS: f64 = TAU64 / 26.0;

/// An absolute animation time — ticks since the game began plus the renderer's
/// sub-tick — folded into a single wing-beat.
///
/// The fold has to happen in `f64`. The clock counts 2,000 ticks a game-day,
/// so a three-year-old colony is past tick 288,000, where an `f32` holds only
/// about 1/32 of a tick and a ten-year-old one 1/16. A wing-beat is 1/4 of a
/// tick long, so handed the raw count the wings stop beating and start
/// strobing: the phase only changes when the clock crosses one of the few
/// values an `f32` still has left. Wrapped first, the value handed on is
/// always a small number and keeps its full precision.
fn beat_phase(time: f64) -> f32 {
    time.rem_euclid(BEAT_TICKS) as f32
}

/// A step-cycle angle folded into one turn, for the same reason as
/// [`beat_phase`]: the gait is a sine of this, so only where it sits in the
/// current cycle means anything.
fn gait_phase(radians: f64) -> f32 {
    radians.rem_euclid(TAU64) as f32
}

/// The comb cell whose drawn hexagon holds screen point `p`, or `None` when the
/// point is off the comb.
///
/// The cells are a true hexagonal lattice, so the hexagon a point falls in is
/// the one whose *centre* is nearest it — and the centre is taken from
/// [`offset_center`], the very function that drew the cell, so the pick and the
/// drawing cannot disagree. Rounding the row first and then solving for the
/// column, as this used to, ignores that the odd rows are staggered half a
/// column across: near a shared edge the rounded row is often the neighbouring
/// one, and the column worked out within it then lands a cell away.
///
/// Only the three rows and two columns around the point can win, so this stays
/// a handful of distance comparisons rather than a search.
fn pick_cell(origin: Pos2, size: f32, cols: usize, rows: usize, p: Pos2) -> Option<(usize, usize)> {
    if cols == 0 || rows == 0 {
        return None;
    }
    let w = SQRT3 * size;
    let row_f = (p.y - origin.y - size) / (1.5 * size);
    let mut best: Option<((usize, usize), f32)> = None;
    for dr in -1..=1 {
        let row = row_f.floor() as i32 + dr;
        if row < 0 || row >= rows as i32 {
            continue;
        }
        let row = row as usize;
        let col_f = (p.x - origin.x - (row % 2) as f32 * (w * 0.5) - w * 0.5) / w;
        for dc in 0..=1 {
            let col = col_f.floor() as i32 + dc;
            if col < 0 || col >= cols as i32 {
                continue;
            }
            let col = col as usize;
            let d = offset_center(origin, size, col, row).distance_sq(p);
            if best.is_none_or(|(_, b)| d < b) {
                best = Some(((col, row), d));
            }
        }
    }
    // A point beyond the comb's edge resolves to the nearest cell too, so it is
    // only a hover once it is actually within a cell of it.
    best.filter(|&(_, d)| d <= size * size).map(|(c, _)| c)
}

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

/// Every bee on the frame, gathered into one mesh rather than drawn one at a
/// time.
///
/// A busy frame carries a few hundred of them, and each used to be about fifty
/// separate shapes — several thousand buffers to build, tessellate and (in the
/// browser, every frame) upload. Accumulated instead, the whole crowd is one.
///
/// It used to be two meshes, because the crowd also cast shadows and a shadow
/// is *on* the wax: all the shadows went down first so that none of them landed
/// on a sister's back. The shadows are gone (see [`creature`]), so the split
/// they existed for is gone with them and the crowd is a single batch again.
#[derive(Default)]
struct Swarm {
    bees: egui::Mesh,
}

impl Swarm {
    /// An empty crowd whose bee mesh is already pointed at the sprite sheet.
    ///
    /// A constructor and not a `Default` because the seeding is not optional:
    /// a bee mesh that has not been through [`bee::crowd`] carries no texture,
    /// so every small bee in it would be drawn by the vector path instead.
    /// `Swarm::default()` let the tests build a crowd that silently took the
    /// other path, which is why this is the only way in.
    fn new(ctx: &egui::Context) -> Self {
        Self {
            bees: bee::crowd(ctx),
        }
    }

    /// Put the crowd on the comb.
    fn emit(self, painter: &egui::Painter) {
        if !self.bees.is_empty() {
            painter.add(egui::Shape::mesh(self.bees));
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
///
/// No shadow. Each bee used to drop a small dark disc on the wax, offset along
/// the comb's light, on the argument that a warm bee on warm wax needs a hard
/// edge put under her somewhere. It has been tried twice and removed twice, and
/// [`super::bee::Bee`] had already written down why: at this size an offset
/// disc does not read as a shadow, it reads as a second grey blob following the
/// bee around. The owner, shown it, said the same thing unprompted. If the
/// crowd ever again seems to sink into the comb, the fix belongs to the bee's
/// own silhouette — a darker rim, more value between body and wings, a hue
/// pulled off the wax's amber — and not to a disc behind her. Removing it also
/// took 13 vertices and 12 triangles per bee per frame off the frame.
#[allow(clippy::too_many_arguments)]
fn creature(swarm: &mut Swarm, c: Pos2, r: f32, heading: f32, beat: f32, vis: f32, look: Look) {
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
    // Inside the hive there is no sun to model by, so a surface is simply
    // darkened by how far it is turned away from the viewer.
    // There is barely any shading to do: these bees are a few pixels across and
    // their colour is information, so it is kept close to full strength.
    let lit = |col: Color32, n: f32| {
        super::palette::lerp(RING, col, 0.74 + 0.26 * n.clamp(0.0, 1.0)).gamma_multiply(vis)
    };
    bee::add(
        &mut swarm.bees,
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
            coat: bee::Coat::banded(caste, body),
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

/// How far ahead of herself a creature on the comb is read to find out which
/// way she is going, in ticks. Short enough that it is still the direction she
/// is travelling *now*, long enough that a bee easing out of a leg at a few
/// thousandths of a cell a tick still has a direction at all.
const LOOK: f64 = 0.3;

/// How fast a bee on the comb may turn her body, in radians per tick.
///
/// A tick is 0.2 s at 1× (see `Speed::X1`), so this is half a turn in 0.4 s,
/// which is about what a worker takes to spin on the spot. It is a *bound*,
/// not a rate: nothing here is made to rotate that has not been asked to.
///
/// It is per *tick* and not per second of wall clock, so the turn runs at the
/// same rate on a 30 Hz machine and a 144 Hz one, speeds up with the clock
/// along with everything else she does, and stops dead when the game is
/// paused. Keyed to frames instead, a fast machine would spin the whole crowd
/// round five times faster than a slow one.
///
/// It also has a floor it must clear: a waggle dancer turns a full `τ` through
/// her return loop in `WAGGLE_RETURN` = 7 ticks, which is 0.90 rad/tick, so
/// anything under that would have her visibly trailing her own dance.
const PIVOT: f32 = std::f32::consts::FRAC_PI_2;

/// Past this many ticks between two drawn frames there is nothing worth
/// carrying across: [`PIVOT`] can turn a creature a full `τ` in `τ/PIVOT` = 4
/// ticks, so a longer gap than that lets every bee reach any heading anyway,
/// and the gap is far more likely to be a reopened hive than a slow frame.
const SETTLE: f64 = 4.0;

/// How fast anything on this comb can possibly travel, in cells per tick —
/// the queen hurrying a lay, at `QUEEN_SPEED` × `QUEEN_MAX_PACE` ≈ 1.13 — with
/// a little over for the step a nurse takes between the cells of her round.
/// A drawn creature that has moved further than this since the last frame is
/// not the creature that was in this slot last frame, so nothing is carried.
const CARRY: f32 = 1.2;

/// Below this much ground covered over the [`LOOK`] window, in cells, there is
/// no direction to be read off a creature and she keeps the one she had. A
/// loafing drone's fidget alone shifts him about 2e-3 of a cell over that
/// window, which is enough to point him somewhere arbitrary every frame.
const STILL: f32 = 4e-3;

/// An angle folded back into `-π..=π`, which is where the shortest way round
/// between two headings lives. Turning from +179° to −179° is a 2° turn and
/// not a 358° one, and the difference between those two readings is a bee
/// spinning her whole body the long way round in front of the player.
fn shortest(d: f32) -> f32 {
    d.sin().atan2(d.cos())
}

/// One creature's drawn facing, carried from frame to frame.
///
/// Both halves are needed. The heading is the thing being smoothed; the
/// position is how the slot knows it still holds the same animal, since the
/// crowd is a plain `Vec` that bees are pushed onto and retired out of, so an
/// index is only an identity for as long as nobody in front of it leaves.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Turn {
    /// Frame-space (column, row) she was drawn at.
    at: (f32, f32),
    /// Screen-space heading she was drawn facing, in `-π..=π`.
    heading: f32,
}

/// Which way every creature on the comb is facing, carried between frames in
/// egui's temp store (the same house pattern as the yard's `Traffic`).
///
/// A heading used to be worked out afresh every frame from whatever direction
/// vector was to hand, so the instant that vector changed — the queen losing
/// her lookahead, a nurse crossing the threshold between "walking" and "stood
/// over a cell", a bee reaching the end of a leg — her whole body changed
/// orientation between one frame and the next. A real bee pivots. Keeping the
/// drawn heading and walking it toward the wanted one at [`PIVOT`] is the only
/// way to say that, because "she has turned a little since last frame" needs a
/// last frame to have happened.
///
/// The cost is 12 bytes a creature (two `f32` of position, one of heading) for
/// as long as the comb view is open: a busy frame draws a few dozen bees, and
/// the slots are indexed by position in `Hive::hall_bees`, so the whole thing
/// is a few kilobytes at worst and no allocation at all after the first frame.
#[derive(Clone, Default)]
struct Facings {
    /// Which comb these were taken on: apiary, hive, frame face. Turning the
    /// page is a different crowd, not the same crowd having turned round.
    on: Option<(usize, usize, usize)>,
    /// The animation time they were taken at, in ticks.
    at: f64,
    /// Ticks since the frame that took them, which is what the slew is paid in.
    dt: f32,
    /// Indexed by position in `Hive::hall_bees`.
    bees: Vec<Option<Turn>>,
    /// Indexed by drone number.
    drones: Vec<Option<Turn>>,
    queen: Option<Turn>,
}

impl Facings {
    /// Start a frame: work out how much time the crowd has had to turn in, and
    /// throw the lot away if what was remembered cannot be about this picture.
    fn open(&mut self, on: (usize, usize, usize), time: f64) {
        let dt = time - self.at;
        if self.on != Some(on) || !(0.0..=SETTLE).contains(&dt) {
            self.bees.clear();
            self.drones.clear();
            self.queen = None;
            self.dt = 0.0;
        } else {
            self.dt = dt as f32;
        }
        self.on = Some(on);
        self.at = time;
    }

    fn bee(&mut self, i: usize) -> &mut Option<Turn> {
        if self.bees.len() <= i {
            self.bees.resize(i + 1, None);
        }
        &mut self.bees[i]
    }

    fn drone(&mut self, i: usize) -> &mut Option<Turn> {
        if self.drones.len() <= i {
            self.drones.resize(i + 1, None);
        }
        &mut self.drones[i]
    }
}

/// Which way to draw a creature now: `slot` is what she was doing last frame,
/// `at` is where on the comb she is being drawn this one, `want` is the
/// heading she is trying to face (or `None` when she is too nearly still for
/// one to be read off her), and `home` is what to face if nothing at all is
/// known about her yet.
///
/// She turns toward `want` at no more than [`PIVOT`] radians a tick, the short
/// way round, whether or not she is travelling: a bee pivots on the spot, and
/// the owner's report is of bees that *stop*, snap round and then go.
///
/// The slew is applied here, to the finished heading, and deliberately not to
/// any of the several formulae that produce one. A worker's heading is chosen
/// from three different sources depending on whether she is walking, stood
/// over a cell of her round, or neither, and nothing makes those three agree —
/// so the moment the choice changes under her the answer jumps even though she
/// has not moved. Downstream of all of them, a change of source is simply a
/// new heading to turn toward.
fn face(slot: &mut Option<Turn>, dt: f32, at: (f32, f32), want: Option<f32>, home: f32) -> f32 {
    // A slot only speaks for this creature if whoever was in it last frame
    // could plausibly have walked to where this one is standing.
    let was = slot.filter(|t| (t.at.0 - at.0).hypot(t.at.1 - at.1) <= CARRY * dt + 0.1);
    let heading = match (was, want) {
        (None, _) => want.unwrap_or(home),
        (Some(t), None) => t.heading,
        (Some(t), Some(want)) => {
            let d = shortest(want - t.heading);
            let step = PIVOT * dt;
            if d.abs() <= step {
                want
            } else {
                shortest(t.heading + step.copysign(d))
            }
        }
    };
    *slot = Some(Turn { at, heading });
    heading
}

/// Where the crowd's facings are kept between frames.
fn comb_facings_id() -> egui::Id {
    egui::Id::new("comb_facings")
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

/// Everything the drawn comb is made of, as one comparable value.
///
/// A missed input here is the worst bug this caching can have: the comb would
/// go on showing an old picture while the colony worked, which reads as the
/// game having frozen rather than as anything being wrong with the drawing. So
/// the parts are listed out with what each of them covers.
///
/// **Not** in the key, deliberately:
///
/// * **The light.** The comb is inside a hive. There is no sun in here: the
///   wax is lit by a fixed convention in [`wax`] (upper-left lip, lower-right
///   inner wall) and the body behind it by the constant `HIVE_DARK`. Nothing
///   in the comb's colour reads [`crate::sim::time::Clock::light`], so keying
///   on it would cost hit rate and buy nothing.
/// * **The tick**, except through the holds below. The comb changes when a
///   cell changes, which `generation` says exactly; a tick on its own means
///   only that time passed.
/// * **The crowd.** Bees, drones, the queen and the vignette are drawn over
///   this mesh every frame and are not in it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct CombKey {
    /// Which frame, and which state of it: cells, cocoons and the pollen
    /// record, all three of which the drawing reads. Stamps are unique across
    /// frames as well as across one frame's history, so this also covers a
    /// frame being moved between boxes or cloned into a nucleus — see
    /// `Frame::generation`.
    generation: u64,
    /// The display overrides a cell is being held under while a bee walks over
    /// to it, and their expiry. See `Hive::shown_frame_key`.
    holds: u64,
    /// The slot the frame is in. Not implied by `generation`: every per-cell
    /// wobble in the wax is seeded off the frame index, so the same comb in a
    /// different slot is a different picture.
    slot: usize,
    /// Where it is drawn and how big, to the bit.
    ///
    /// Deliberately *not* quantised. A quantised size would have to be the
    /// size actually drawn at — otherwise the cached mesh is not the picture
    /// the view would have produced — and the comb is about 70 hex radii wide,
    /// so the 0.25 pt step the plan suggested would snap its width in jumps of
    /// ~17 pt and its height in jumps of ~4 pt. That is plainly visible, and it
    /// buys nothing: unlike a light level or a clock, the hex size is a step
    /// function of the window layout, not a continuously moving quantity. It
    /// holds perfectly still until the player drags a window edge, and while
    /// they are dragging it, rebuilding every frame is the correct behaviour
    /// and is what happens today.
    origin: (u32, u32),
    size: u32,
    /// The opening in the woodwork, which the border cells' wax is stretched
    /// out to. Follows from `origin` and `size` today, but it is an input to
    /// the mesh, so it is in the key.
    combed: (u32, u32, u32, u32),
}

impl CombKey {
    fn of(
        hive: &crate::sim::Hive,
        sel: usize,
        tick: u64,
        origin: Pos2,
        size: f32,
        combed: Rect,
    ) -> Self {
        Self {
            generation: hive.frames[sel].generation(),
            holds: hive.shown_frame_key(sel, tick),
            slot: sel,
            origin: (origin.x.to_bits(), origin.y.to_bits()),
            size: size.to_bits(),
            combed: (
                combed.left().to_bits(),
                combed.top().to_bits(),
                combed.right().to_bits(),
                combed.bottom().to_bits(),
            ),
        }
    }
}

type CombCache = super::cache::Cache<CombKey, egui::epaint::Mesh>;

/// Where the comb cache lives between frames. All three views that draw comb —
/// the hive, the frame bench and the split preview — share it, which is why it
/// is in egui's data store rather than threaded through their signatures.
fn comb_cache_id() -> egui::Id {
    egui::Id::new("comb_mesh_cache")
}

/// Build the static comb: the border wax that welds the sheet to the timber,
/// and every cell's lit socket and contents.
///
/// The whole thing goes into one vertex-coloured mesh. A frame is hundreds of
/// cells and each is several shaded polygons, which is far too much to hand
/// the tessellator as separate shapes — and, now, far too much to rebuild
/// between one bee's step and the next.
fn build_comb_mesh(
    hive: &crate::sim::Hive,
    sel: usize,
    tick: u64,
    origin: Pos2,
    size: f32,
    combed: Rect,
) -> egui::epaint::Mesh {
    let frame = &hive.frames[sel];
    let cols = FRAME_COLS;
    let rows = frame.rows;
    let mut mesh = egui::epaint::Mesh::default();

    // How dark each cell's wax is, from the cocoons the simulation has recorded
    // in it: the nest goes from gold to near-black as it raises brood, while
    // the honey arch above it stays pale however long it is worked over.
    let stain = stain_map(frame, cols, rows);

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

    // A cell being built, filled or laid keeps its old look until the bee (or,
    // for a new egg, the queen) working it has walked over and settled —
    // mirroring the terminal view — so nothing pops into place. The holds are
    // read once for the frame rather than searched for per cell.
    let shown = hive.shown_frame(sel, tick);
    for y in 0..rows {
        for x in 0..cols {
            let cell = shown.get(x, y);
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
    mesh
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
///
/// This is the view's answer to "what am I looking at". Nothing on a frame is
/// labelled, several classes of cell are necessarily close in colour, and the
/// comb carries history — which flower a cell's pollen came off, how many
/// generations of brood have been raised in it — that no amount of palette
/// work can show. So the hover says it in words.
///
/// Amounts are given in grams off [`crate::sim::scale`], not in the game's own
/// store units, because "about 3 g" is a thing a beekeeper can picture and
/// "4 u" is not. (G4 does this for the whole interface; this is the comb's
/// share of it.)
fn cell_info(f: &Frame, x: usize, y: usize, cell: Cell) -> Vec<String> {
    let ci = Frame::idx(x, y);
    // Each store is measured against its own cell capacity: a pollen cell
    // holds several times what a cell of open nectar does.
    let pct = |c: Cell| (c.fill_frac() * 100.0).clamp(0.0, 100.0);
    // Liquid stores and bee bread are weighed on different scales: a cell of
    // packed pollen is both denser and heavier than a cell of honey.
    let grams = |c: Cell| {
        let kg = if c.is_pollen_store() {
            crate::sim::scale::pollen_kg(c.amount())
        } else {
            crate::sim::scale::honey_kg(c.amount())
        };
        let g = kg * 1000.0;
        if g >= 10.0 {
            format!("{g:.0} g")
        } else {
            format!("{g:.1} g")
        }
    };
    let store = |what: &str, c: Cell| format!("{what} · {:.0}% full · {}", pct(c), grams(c));
    let line = match cell {
        Cell::Bare => "Bare foundation, not yet drawn out".to_string(),
        Cell::Comb => "Drawn comb, empty".to_string(),
        Cell::Honey(_) => store("Ripe honey", cell),
        Cell::CappedHoney(_) => store("Capped honey", cell),
        Cell::Nectar(_) => store("Nectar, still ripening", cell),
        Cell::Syrup(_) => store("Fed syrup", cell),
        Cell::Pollen(_) => format!("Raw pollen{} · {}", pollen_from(f, ci), grams(cell)),
        Cell::BeeBread(_) => format!("Bee bread{} · {}", pollen_from(f, ci), grams(cell)),
        Cell::Egg { age } => brood_line("Egg", age, EGG_TICKS, "hatch"),
        Cell::Larva { age } => brood_line("Larva", age, LARVA_TICKS, "cap"),
        Cell::Capped { age } => brood_line("Capped worker brood", age, CAPPED_TICKS, "emerge"),
    };
    let mut out = vec![format!("Cell ({x}, {y})"), line];
    // What the comb itself has been used for. Every pupa leaves her cocoon
    // behind, so this is both why the cell is the colour it is and a thing the
    // beekeeper acts on: old brood comb is what gets culled out of a hive.
    out.push(match f.cocoons_at(ci) {
        0 => "Comb never used for brood".to_string(),
        1 => "Comb used for 1 brood cycle".to_string(),
        n => format!("Comb used for {n} brood cycles"),
    });
    out
}

/// " — white clover", where the flower a cell's pollen was packed from is
/// recorded; nothing at all where it is not, which is the case for the comb a
/// bought nucleus arrives on and for anything stored before the game recorded
/// it. Reads [`Frame::pollen_at`], the same record the cell is coloured from.
fn pollen_from(f: &Frame, ci: usize) -> String {
    match f.pollen_at(ci) {
        Some(crate::pollen::Source::Flower(s)) => format!(" — {}", s.name().to_lowercase()),
        Some(crate::pollen::Source::Patty) => " — pollen substitute patty".to_string(),
        None => String::new(),
    }
}

/// Describe a brood cell's development in human terms: how long it has been in
/// this stage (in simulated days) and how far it is toward the next stage,
/// rather than a raw tick count.
fn brood_line(label: &str, age: u32, stage_ticks: u32, next: &str) -> String {
    let days = age as f32 / TICKS_PER_DAY as f32;
    let pct = (age as f32 / stage_ticks as f32 * 100.0).clamp(0.0, 100.0);
    format!("{label} · {days:.1} days ({pct:.0}% to {next})")
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::sim::MapKind;

    /// A colony with comb worth drawing, and the hive open.
    fn hive_app() -> crate::App {
        let mut app = crate::App::with_seed_map(7, MapKind::Procedural { w: 24, h: 16 });
        app.view = crate::app::ViewMode::Hive;
        for _ in 0..600 {
            app.tick();
        }
        app
    }

    const RECT: egui::Rect = egui::Rect {
        min: egui::Pos2 { x: 0.0, y: 0.0 },
        max: egui::Pos2 { x: 900.0, y: 500.0 },
    };

    /// Draw one headless frame of the comb into `ctx`, returning the shapes it
    /// produced and how many times the comb mesh has been built since `ctx`
    /// was made.
    fn draw(ctx: &egui::Context, app: &crate::App, rect: egui::Rect) -> (Vec<egui::Shape>, usize) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, rect.max.to_vec2())),
            ..Default::default()
        };
        let out = ctx.run_ui(input, |ui| draw_comb(ui, app, 0.0, rect));
        let builds = ctx.data_mut(|d| {
            d.get_temp::<CombCache>(comb_cache_id())
                .map(|c| c.stats().0)
                .unwrap_or(0)
        });
        (out.shapes.into_iter().map(|c| c.shape).collect(), builds)
    }

    /// The comb mesh out of a frame's shapes: everything the comb lays down
    /// goes into one mesh, and it is far the largest thing on the frame.
    fn comb_mesh(shapes: &[egui::Shape]) -> egui::epaint::Mesh {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Mesh(m) => Some((**m).clone()),
                _ => None,
            })
            .max_by_key(|m| m.vertices.len())
            .expect("the comb draws a mesh")
    }

    /// A mesh's geometry as one number: how many vertices, where they are and
    /// what colour they are. Two meshes with the same digest draw the same
    /// picture.
    fn digest(m: &egui::epaint::Mesh) -> (usize, usize, u64) {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0100_0000_01b3);
        };
        for v in &m.vertices {
            mix(v.pos.x.to_bits() as u64);
            mix(v.pos.y.to_bits() as u64);
            mix(v
                .color
                .to_array()
                .iter()
                .fold(0u64, |a, &c| a << 8 | c as u64));
        }
        for i in &m.indices {
            mix(*i as u64);
        }
        (m.vertices.len(), m.indices.len(), h)
    }

    /// **The load-bearing test of this cache.** A comb served out of the cache
    /// is the same comb, vertex for vertex and colour for colour, as one built
    /// from scratch.
    ///
    /// There is no display to check this on, so this is the only thing between
    /// a keying mistake and a player looking at a frozen frame.
    #[test]
    fn a_cached_comb_is_the_comb_that_would_have_been_built() {
        let app = hive_app();

        // Cold: a context that has never drawn this comb.
        let cold = egui::Context::default();
        let (shapes, builds) = draw(&cold, &app, RECT);
        assert_eq!(builds, 1, "the first draw must build");
        let fresh = digest(&comb_mesh(&shapes));

        // Warm: the same comb again, served out of the cache.
        let (shapes, builds) = draw(&cold, &app, RECT);
        assert_eq!(builds, 1, "the second draw must not build");
        assert_eq!(
            digest(&comb_mesh(&shapes)),
            fresh,
            "the cached comb differs"
        );

        // And a context that has never seen it agrees with both.
        let other = egui::Context::default();
        let (shapes, _) = draw(&other, &app, RECT);
        assert_eq!(digest(&comb_mesh(&shapes)), fresh);
        assert!(fresh.0 > 1000, "a frame of comb is thousands of vertices");
    }

    /// Nothing changed, so nothing is rebuilt — however many frames go by.
    #[test]
    fn a_still_comb_is_built_once() {
        let app = hive_app();
        let ctx = egui::Context::default();
        for _ in 0..30 {
            draw(&ctx, &app, RECT);
        }
        let (_, builds) = draw(&ctx, &app, RECT);
        assert_eq!(builds, 1, "a comb that nothing touched was rebuilt");
    }

    /// Each of the four things that change the picture forces a rebuild. A
    /// missed one here is a comb that stops updating.
    #[test]
    fn every_change_to_the_picture_rebuilds_it() {
        let ctx = egui::Context::default();
        let mut app = hive_app();
        let (_, mut builds) = draw(&ctx, &app, RECT);
        assert_eq!(builds, 1);

        let mut step = |app: &crate::App, rect, why: &str| {
            let (_, b) = draw(&ctx, app, rect);
            assert_eq!(b, builds + 1, "{why} did not rebuild the comb");
            builds = b;
        };

        // A cell.
        let sel = app.current_hive().selected_frame;
        app.current_hive_mut().frames[sel].set(5, 5, Cell::CappedHoney(6.0));
        step(&app, RECT, "a changed cell");

        // Cocoons: the wax darkens, but no cell's contents move.
        app.current_hive_mut().frames[sel].add_cocoon(Frame::idx(6, 5));
        step(&app, RECT, "a new cocoon");

        // The pollen record: the cell's colour, with the cell unchanged.
        app.current_hive_mut().frames[sel]
            .set_pollen(Frame::idx(7, 5), crate::pollen::Source::from_code(1));
        step(&app, RECT, "a changed pollen record");

        // A size change.
        let smaller = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(700.0, 420.0));
        step(&app, smaller, "a resized view");

        // A work spot: the cell is unchanged, but a bee is walking over to it
        // and the frame must show its old look until she arrives.
        let tick = app.clock.tick;
        app.current_hive_mut()
            .work_spots
            .push(crate::sim::WorkSpot {
                frame: sel,
                idx: Frame::idx(9, 5),
                display: Cell::Bare,
                reveal_at: tick + 50,
            });
        step(&app, RECT, "a new work spot");

        // ...and the hold expiring, which mutates nothing at all: the spot is
        // still in the list, the clock has simply passed it.
        app.clock.tick = tick + 60;
        step(&app, RECT, "a work spot expiring");
    }

    /// Drawing more distinct combs than the cache holds keeps it at the bound
    /// rather than growing it. Done by resizing, which is the key component
    /// that can take unboundedly many values — a box only has so many frames.
    #[test]
    fn the_comb_cache_stays_bounded() {
        let ctx = egui::Context::default();
        let mut app = hive_app();
        let n = app.current_hive().frames.len();
        for f in 0..n {
            app.current_hive_mut().selected_frame = f;
            draw(&ctx, &app, RECT);
        }
        for i in 0..40 {
            let w = 700.0 + i as f32 * 3.0;
            draw(
                &ctx,
                &app,
                egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(w, 420.0)),
            );
        }
        let held = ctx.data_mut(|d| d.get_temp::<CombCache>(comb_cache_id()).unwrap().len());
        assert_eq!(held, super::super::cache::CAPACITY);
    }

    /// The crowd on a frame is one shape however many bees are on it.
    ///
    /// This used to assert two shapes — shadows first, bees on top — because
    /// every bee dropped a disc on the wax and a shadow has to go under the
    /// whole crowd rather than over a sister's back. The shadows are gone (see
    /// [`creature`]), and what is worth protecting is what was worth protecting
    /// then: that a crowd of any size is *batched*, not drawn bee by bee. A
    /// frame of sixty bees that comes out as sixty shapes is the regression
    /// this guards, on a view the browser build re-uploads every frame.
    ///
    /// Both the crowd and the bare bees it is measured against are built
    /// through [`Swarm::new`]/[`bee::crowd`], the same way `draw_comb` does, so
    /// that they go down the path the view actually uses. Built from a bare
    /// `Mesh` they would take the vector path instead, and the test would both
    /// measure the wrong drawing and compare two different ones.
    #[test]
    fn the_crowd_is_one_batched_mesh() {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(400.0, 300.0),
            )),
            ..Default::default()
        };
        const BEES: usize = 60;
        let out = ctx.run_ui(input, |ui| {
            let mut swarm = Swarm::new(ui.ctx());
            for i in 0..BEES {
                creature(
                    &mut swarm,
                    pos2(20.0 + (i % 10) as f32 * 30.0, 20.0 + (i / 10) as f32 * 40.0),
                    9.0,
                    0.3,
                    0.0,
                    1.0,
                    Look::worker(Color32::from_rgb(200, 170, 60)),
                );
            }
            let bees = swarm.bees.vertices.len();
            assert!(
                bees > BEES,
                "sixty bees should be more than {bees} vertices"
            );
            swarm.emit(ui.painter());
        });
        let shapes: Vec<egui::Shape> = out.shapes.into_iter().map(|c| c.shape).collect();
        assert_eq!(shapes.len(), 1, "sixty bees should be one shape");
        let egui::Shape::Mesh(mesh) = &shapes[0] else {
            panic!("the crowd should be a mesh");
        };
        assert_ne!(
            mesh.texture_id,
            egui::TextureId::default(),
            "the comb's bees should come off the sprite sheet, not the vector path"
        );
        // Every bee in the one mesh and nothing else in it. The crowd is
        // measured against sixty bare bees drawn straight through `bee::add`,
        // so any per-bee extra the comb view adds under or behind them — a
        // shadow disc, a backing plate — shows up as a surplus of vertices
        // here rather than only on the owner's screen. The bare mesh is seeded
        // from `bee::crowd` for the same reason the swarm is: an untextured
        // mesh would send these bees down the vector path and compare a
        // drawing against a different drawing.
        let mut bare = bee::crowd(&ctx);
        let lit = |col: Color32, n: f32| {
            crate::gui::palette::lerp(RING, col, 0.74 + 0.26 * n.clamp(0.0, 1.0))
                .gamma_multiply(1.0)
        };
        for i in 0..BEES {
            bee::add(
                &mut bare,
                pos2(20.0 + (i % 10) as f32 * 30.0, 20.0 + (i / 10) as f32 * 40.0),
                bee::scale_for(9.0),
                &bee::Bee {
                    lit: &lit,
                    light: 0.8,
                    key_side: 0.0,
                    pose: bee::Pose::Top { heading: 0.3 },
                    beat: 0.0,
                    pollen: 0.0,
                    pollen_color: bee::POLLEN_UNKNOWN,
                    walk: 0.0,
                    gait: 0.0,
                    tongue: 0.0,
                    wing: 0.0,
                    coat: bee::Coat::banded(bee::Caste::Worker, Color32::from_rgb(200, 170, 60)),
                    caste: bee::Caste::Worker,
                },
            );
        }
        assert_eq!(
            mesh.vertices.len(),
            bare.vertices.len(),
            "the crowd carries geometry that is not bee"
        );
    }

    /// A cheap deterministic stream, so the sampling below doesn't need an RNG
    /// dependency and every run tests the same points.
    struct Lcg(u64);

    impl Lcg {
        fn next_f32(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((self.0 >> 33) as f32) / ((1u64 << 31) as f32)
        }
    }

    /// Whether a point lies inside the pointy-top hexagon of circumradius
    /// `size` about the origin — the shape `wax::socket` actually paints.
    fn in_hex(dx: f32, dy: f32, size: f32) -> bool {
        let (dx, dy) = (dx.abs(), dy.abs());
        dx <= SQRT3 * size * 0.5 && dy <= size - dx / SQRT3
    }

    /// Hovering a cell picks the cell drawn under the pointer.
    ///
    /// Every point inside a cell's drawn hexagon must resolve to that cell.
    /// This is the whole of the bug: the old picker rounded the row and then
    /// solved for the column within it, which near a shared edge named the
    /// neighbouring row and so landed a cell across.
    #[test]
    fn a_point_inside_a_cell_picks_that_cell() {
        let origin = Pos2::new(31.0, 17.0);
        let size = 9.0;
        let (cols, rows) = (14usize, 22usize);
        let mut rng = Lcg(0x5EED);
        let (mut tried, mut hit) = (0u32, 0u32);
        while tried < 10_000 {
            let col = (rng.next_f32() * cols as f32) as usize % cols;
            let row = (rng.next_f32() * rows as f32) as usize % rows;
            // Rejection-sample a point inside the hexagon itself.
            let dx = (rng.next_f32() * 2.0 - 1.0) * size;
            let dy = (rng.next_f32() * 2.0 - 1.0) * size;
            if !in_hex(dx, dy, size * 0.999) {
                continue;
            }
            tried += 1;
            let c = offset_center(origin, size, col, row);
            if pick_cell(origin, size, cols, rows, Pos2::new(c.x + dx, c.y + dy))
                == Some((col, row))
            {
                hit += 1;
            }
        }
        assert_eq!(
            hit,
            tried,
            "{} of {tried} points picked a cell they were not drawn in",
            tried - hit
        );
    }

    /// The pick is a hover only over the comb, not anywhere in the panel.
    #[test]
    fn a_point_off_the_comb_picks_nothing() {
        let origin = Pos2::new(0.0, 0.0);
        let size = 9.0;
        assert_eq!(
            pick_cell(origin, size, 10, 10, Pos2::new(-60.0, 40.0)),
            None
        );
        assert_eq!(
            pick_cell(origin, size, 10, 10, Pos2::new(40.0, -60.0)),
            None
        );
        assert_eq!(pick_cell(origin, size, 0, 0, Pos2::new(1.0, 1.0)), None);
    }

    /// The animation clock still moves in a decade-old colony.
    ///
    /// A wing-beat lasts about a quarter of a tick, and by year ten the tick
    /// count is near a million, where an `f32` resolves about 1/16 of a tick:
    /// held that way the phase sticks for frames at a time and the wings
    /// strobe. Folding in `f64` first keeps every sub-tick distinct.
    #[test]
    fn the_wing_beat_keeps_moving_in_an_old_colony() {
        let tick: u64 = 10 * 48 * 4 * 2_000;
        let mut seen: Vec<f32> = Vec::new();
        let mut stuck_in_f32 = 0;
        let mut last_f32 = f32::NAN;
        for k in 0..24 {
            let sub = k as f32 * 0.01;
            seen.push(beat_phase(tick as f64 + sub as f64));
            let old = (tick as f32 + sub).rem_euclid(BEAT_TICKS as f32);
            if old == last_f32 {
                stuck_in_f32 += 1;
            }
            last_f32 = old;
        }
        assert!(
            stuck_in_f32 > 0,
            "the f32 clock is expected to stick at this age"
        );
        for (i, a) in seen.iter().enumerate() {
            for b in &seen[i + 1..] {
                assert!(
                    (a - b).abs() > 1e-6,
                    "two sub-ticks a frame apart share a wing-beat phase"
                );
            }
        }
    }

    /// The sim reserves room round a dance floor in cell widths; this view
    /// stretches a dance's `y` by the row aspect. The two have to be the same
    /// number or the reserved room is the wrong size.
    #[test]
    fn the_drawn_row_aspect_is_the_one_the_sim_reserves_room_for() {
        assert!(
            (ROW_ASPECT - crate::sim::COMB_ROW_ASPECT).abs() < 1e-6,
            "{ROW_ASPECT} vs {}",
            crate::sim::COMB_ROW_ASPECT
        );
    }

    /// A dancer anchored as near the comb's edge as the sim will put her still
    /// keeps her whole figure-eight on the wax, so she never dims mid-dance.
    ///
    /// Drawn position, not sim position: the dance is isotropic in cell widths
    /// and this view stretches it vertically, which is what made the bottom
    /// edge the one that bit. The sun swings the run round through the dance,
    /// so every angle has to hold, and the run reaches furthest for the most
    /// distant patch anyone can advertise.
    #[test]
    fn a_dancer_on_the_edge_of_the_floor_never_fades() {
        use crate::sim::Dance;

        let (cols, rows) = (crate::sim::interior::FRAME_COLS, 20usize);
        let margin = Dance::max_extent();
        let worst = [
            (margin, margin * ROW_ASPECT),
            (
                cols as f32 - 1.0 - margin,
                rows as f32 - 1.0 - margin * ROW_ASPECT,
            ),
        ];
        let mut least = 1.0_f32;
        for (ax, ay) in worst {
            for k in 0..360 {
                let angle = k as f32 * std::f32::consts::TAU / 360.0;
                // A run long enough to be clamped to its longest, which is the
                // widest figure-eight the dance floor ever has to hold.
                let d = Dance { angle, run: 1e6 };
                for step in 0..400 {
                    let t = step as f32 * 0.05;
                    let (dx, dy) = d.offset(t);
                    least = least.min(edge_fade(ax + dx, ay + dy * ROW_ASPECT, cols, rows));
                }
            }
        }
        assert!(
            least >= 1.0,
            "a dancer on the edge of the floor dims to {least}"
        );
    }

    /// The gait angle folds into one turn without losing the sub-tick either.
    #[test]
    fn the_gait_folds_into_a_single_turn() {
        let a = gait_phase(1_000_000.0 * TAU64 + 1.0);
        assert!((0.0..TAU64 as f32).contains(&a));
        assert!(
            (a - 1.0).abs() < 1e-4,
            "phase {a} should be 1 radian into the turn"
        );
    }
}

/// Tests for how the crowd on the comb *turns*, as opposed to where it stands.
///
/// Every one of these drives the real [`draw_comb`] and then reads the drawn
/// headings back out of [`Facings`], which is the same value the painter was
/// handed — so none of them can pass on a fix that was never wired into the
/// picture. The sim is held still and the animation clock is moved by hand, so
/// a sweep is a continuous slice of one moment rather than a stack of
/// different worlds.
#[cfg(test)]
mod facing_tests {
    use super::*;
    use crate::sim::MapKind;
    use crate::sim::hive::{Chore, HallBee, HallJob, QueenLeg};

    const RECT: egui::Rect = egui::Rect {
        min: egui::Pos2 { x: 0.0, y: 0.0 },
        max: egui::Pos2 { x: 900.0, y: 500.0 },
    };

    /// A colony with comb worth drawing and nobody but the creatures a test
    /// puts on it: the crowd and the queen's plan are both emptied, so each
    /// fixture below is the only thing moving.
    fn bare() -> crate::App {
        let mut app = crate::App::with_seed_map(7, MapKind::Procedural { w: 24, h: 16 });
        app.view = crate::app::ViewMode::Hive;
        for _ in 0..600 {
            app.tick();
        }
        let hive = app.current_hive_mut();
        hive.selected_frame = 0;
        hive.hall_bees.clear();
        hive.queen_anim.legs.clear();
        hive.queen_anim.ready = false;
        app
    }

    /// Draw one headless frame of the comb at animation time `time`, and give
    /// back what every creature on it was drawn facing.
    ///
    /// `time` is set on the clock rather than reached by ticking, so the whole
    /// sweep sees one unchanging world and the only thing moving is the
    /// renderer's own clock — which is exactly the slice of time the player
    /// sees between two repaints.
    fn at(ctx: &egui::Context, app: &mut crate::App, time: f64) -> Facings {
        app.clock.tick = time.floor() as u64;
        let sub = (time - time.floor()) as f32;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, RECT.max.to_vec2())),
            ..Default::default()
        };
        let _ = ctx.run_ui(input, |ui| draw_comb(ui, &*app, sub, RECT));
        ctx.data_mut(|d| {
            d.get_temp::<Facings>(comb_facings_id())
                .expect("the comb records what its crowd is facing")
        })
    }

    /// Draw `(to - from) / step` frames in sequence and collect them.
    fn sweep(app: &mut crate::App, from: f64, to: f64, step: f64) -> Vec<Facings> {
        let ctx = egui::Context::default();
        let n = ((to - from) / step).round() as usize;
        (0..=n)
            .map(|i| at(&ctx, app, from + i as f64 * step))
            .collect()
    }

    /// The largest single-frame change in one creature's drawn heading over a
    /// sweep, in degrees, taking the *shortest* way round each time — compared
    /// raw, a bee who spun 358° the wrong way would read as a 2° correction.
    fn worst(f: &[Facings], pick: impl Fn(&Facings) -> Option<Turn>) -> f32 {
        f.windows(2)
            .filter_map(|w| Some((pick(&w[0])?, pick(&w[1])?)))
            .map(|(a, b)| shortest(b.heading - a.heading).abs().to_degrees())
            .fold(0.0, f32::max)
    }

    /// The largest single-frame jump in a creature's drawn position over a
    /// sweep, in comb cells.
    fn worst_step(f: &[Facings], pick: impl Fn(&Facings) -> Option<Turn>) -> f32 {
        f.windows(2)
            .filter_map(|w| Some((pick(&w[0])?, pick(&w[1])?)))
            .map(|(a, b)| (b.at.0 - a.at.0).hypot(b.at.1 - a.at.1))
            .fold(0.0, f32::max)
    }

    /// A sweep step fine enough to be a plausible repaint — 1/8 of the [`LOOK`]
    /// window — and the most a creature may turn across one of them.
    const STEP: f64 = LOOK / 8.0;
    fn bound() -> f32 {
        (PIVOT * STEP as f32).to_degrees() + 0.01
    }

    fn queen(f: &Facings) -> Option<Turn> {
        f.queen
    }
    fn bee0(f: &Facings) -> Option<Turn> {
        f.bees.first().copied().flatten()
    }

    /// Stand the queen on one spot and leave her there.
    fn parked_queen(app: &mut crate::App, heading: f32) {
        let hive = app.current_hive_mut();
        hive.queen_anim.heading = heading;
        hive.queen_anim.ready = true;
        hive.queen_anim.legs.push_back(QueenLeg {
            frame: 0,
            from: (10.0, 5.0),
            to: (10.0, 5.0),
            depart: 0,
            arrive: 1,
            until: u64::MAX,
        });
    }

    /// **The queen's bug, in its purest form.** A queen who is not walking
    /// anywhere has no direction to read off her, and `atan2(0, 0)` is `0.0`
    /// — due east. She used to be pointed there outright.
    #[test]
    fn a_queen_standing_still_is_not_turned_to_face_east() {
        let mut app = bare();
        parked_queen(&mut app, 2.4);
        let f = sweep(&mut app, 1_000.0, 1_002.0, STEP);
        let h = queen(f.last().expect("a swept frame")).expect("the queen is drawn");
        let want = screen_heading(2.4);
        assert!(
            shortest(h.heading - want).abs() < 1e-3,
            "a standing queen should hold her stroll heading {want:.3}, not face {:.3}",
            h.heading
        );
        assert!(
            shortest(h.heading).abs() > 0.5,
            "she should not be facing east ({:.3} rad)",
            h.heading
        );
        assert_eq!(
            worst(&f, queen),
            0.0,
            "a queen who has not moved has not turned"
        );
    }

    /// Her other way of snapping east: the 0.3-tick lookahead that gives her a
    /// heading lands on the frame face she is walking onto next, which is not
    /// the one being drawn, so there is nothing to read. (The lookahead cannot
    /// come back empty while she is still being drawn — `leg_at` falls back on
    /// her last leg — so landing on another face is the whole of this case.)
    #[test]
    fn a_queen_stepping_onto_another_frame_keeps_the_heading_she_had() {
        let mut app = bare();
        {
            let hive = app.current_hive_mut();
            hive.queen_anim.heading = 0.0;
            hive.queen_anim.ready = true;
            // North-west across this face, then away onto frame 1.
            hive.queen_anim.legs.push_back(QueenLeg {
                frame: 0,
                from: (14.0, 7.0),
                to: (10.0, 3.0),
                depart: 1_000,
                arrive: 1_020,
                until: 1_020,
            });
            hive.queen_anim.legs.push_back(QueenLeg {
                frame: 1,
                from: (10.0, 3.0),
                to: (6.0, 3.0),
                depart: 1_020,
                arrive: 1_040,
                until: 1_040,
            });
        }
        // Up to 1,020 she is drawn on frame 0; from 1,019.7 her lookahead is
        // already on frame 1.
        let f = sweep(&mut app, 1_010.0, 1_019.99, STEP);
        // The leg is a straight line, so across the whole sweep — including
        // the last 0.3 ticks of it, where the lookahead has nothing to say —
        // there is not a degree of turning to be done. The floor is not
        // exactly zero because her ease-out flattens the step the direction is
        // read from to a few ten-thousandths of a cell, which costs the angle
        // its last couple of digits; a slew moving at all would show up at
        // `PIVOT · STEP` = 3.4° a frame.
        assert!(
            worst(&f, queen) < 0.05,
            "the queen turned {:.3}° as her lookahead left the face",
            worst(&f, queen)
        );
        let h = queen(f.last().expect("a swept frame")).expect("the queen is drawn");
        assert!(
            h.heading < -1.0,
            "she walks up and to the left, so she should still be facing that way, not {:.3}",
            h.heading
        );
    }

    /// She is not drawn askew, and never was: the heading used to be measured
    /// between two *screen* points, and now it is a frame-space heading put
    /// through [`screen_heading`]. [`comb_creature_point`] is a plain scaling
    /// of √3·size across by 1.5·size down, which is exactly the scaling
    /// `screen_heading` applies, so the two are the same number.
    #[test]
    fn the_queen_faces_the_way_she_is_actually_going() {
        let origin = Pos2::new(13.0, 29.0);
        let size = 11.0;
        for (dx, dy) in [(1.0, 0.3), (-0.4, 2.0), (-1.0, -1.0), (0.0, -0.7)] {
            let a = comb_creature_point(origin, size, 10.0, 5.0);
            let b = comb_creature_point(origin, size, 10.0 + dx, 5.0 + dy);
            let screen = (b.y - a.y).atan2(b.x - a.x);
            let framed = screen_heading(dy.atan2(dx));
            assert!(
                shortest(screen - framed).abs() < 1e-5,
                "({dx}, {dy}): screen {screen:.5} vs frame-space {framed:.5}"
            );
        }
    }

    /// **The workers' bug, in its purest form.** A bee's heading comes from one
    /// of three formulae depending on what she is doing, and nothing makes them
    /// agree — a `Chore::Clean` bee stands perfectly still over her cell and her
    /// round still steps on, so once a visit the second formula hands her a
    /// fresh direction drawn from an unrelated point on her patch. She was
    /// pointed straight at it. The owner's words: they "stop, then snap a large
    /// number of degrees to a new heading and then go".
    ///
    /// She must still *get* there — a bee pivots on the spot, so a slew that
    /// only turned a bee who was travelling would leave the snap in place and
    /// merely defer it.
    #[test]
    fn a_standing_worker_pivots_to_her_new_heading_instead_of_snapping_to_it() {
        let mut app = bare();
        app.current_hive_mut().hall_bees.push(
            HallBee::new(0, (10.0, 5.0), (10.0, 5.0), 900, HallJob::Resident)
                .doing(Chore::Clean)
                .holding(u64::MAX),
        );
        let f = sweep(&mut app, 1_000.0, 1_120.0, STEP);
        assert!(
            worst(&f, bee0) <= bound(),
            "a standing bee jumped {:.1}° in one frame",
            worst(&f, bee0)
        );
        assert_eq!(
            worst_step(&f, bee0),
            0.0,
            "this fixture does not move her at all"
        );
        // Her round steps on several times across 120 ticks, so a bee who
        // simply froze would pass the bound above without ever turning.
        let turned = f
            .windows(2)
            .filter_map(|w| Some((bee0(&w[0])?, bee0(&w[1])?)))
            .map(|(a, b)| shortest(b.heading - a.heading).abs())
            .sum::<f32>();
        assert!(
            turned > 1.0,
            "she should pivot while standing; she turned {turned:.3} rad in all"
        );
    }

    /// A nurse through her whole visit — walk across, settle, run the tongue
    /// out, hold, withdraw, walk on — which is where the heading crosses
    /// between "read off her velocity" and "read off her round" and back
    /// again. The sweep is checked to contain both crossings, so this cannot
    /// quietly stop covering the transition it exists for.
    #[test]
    fn a_nurse_through_a_whole_visit_never_jumps() {
        let mut app = bare();
        app.current_hive_mut().hall_bees.push(
            HallBee::new(0, (9.0, 4.0), (10.0, 5.0), 980, HallJob::Resident)
                .doing(Chore::Nurse)
                .holding(u64::MAX),
        );
        let seed = bee_seed(&app.current_hive().hall_bees[0]);
        let period = VISIT_TICKS * (0.7 + ((seed >> 16) % 256) as f32 / 256.0 * 0.8);
        let delay = (seed >> 40) as f32 / (1u64 << 24) as f32 * period;
        let start = 1_000.0 + delay as f64;
        let f = sweep(&mut app, start, start + 2.0 * period as f64, STEP);
        assert!(
            worst(&f, bee0) <= bound(),
            "a nurse jumped {:.1}° in one frame",
            worst(&f, bee0)
        );
        // The drawn positions are the sweep's own, so "how far she covers over
        // the lookahead window" is eight samples apart — no second copy of the
        // draw's arithmetic to drift out of step with it.
        let covered: Vec<f32> = (0..f.len().saturating_sub(8))
            .filter_map(|i| {
                let (a, b) = (bee0(&f[i])?, bee0(&f[i + 8])?);
                Some((b.at.0 - a.at.0).hypot(b.at.1 - a.at.1))
            })
            .collect();
        let walking = covered.iter().filter(|&&c| c > 1e-3).count();
        assert!(
            walking > 0 && walking < covered.len(),
            "the sweep must cross the walking/standing threshold both ways \
             ({walking} of {} samples walking)",
            covered.len()
        );
    }

    /// Nobody slides across the comb either: a fix for how they turn must not
    /// have introduced a jump in where they stand.
    #[test]
    fn nobody_on_the_comb_jumps_across_it() {
        let mut app = bare();
        parked_queen(&mut app, 1.0);
        app.current_hive_mut().hall_bees.push(
            HallBee::new(0, (6.0, 3.0), (16.0, 9.0), 1_000, HallJob::Resident)
                .doing(Chore::Nurse)
                .holding(u64::MAX),
        );
        let f = sweep(&mut app, 1_000.0, 1_060.0, STEP);
        // A bee walks at most `CARRY` cells a tick, so a frame of `STEP` ticks
        // can carry her this far and no further.
        let cap = CARRY * STEP as f32;
        for (who, step) in [
            ("a worker", worst_step(&f, bee0)),
            ("the queen", worst_step(&f, queen)),
        ] {
            assert!(
                step <= cap,
                "{who} moved {step:.4} cells in one frame, past the {cap:.4} a walk allows"
            );
        }
    }

    /// Turning from just under +π to just over −π is a whisker of a turn, not
    /// very nearly a whole one. Compared raw rather than shortest, this is the
    /// one mistake that makes a bee spin her entire body the long way round.
    #[test]
    fn a_turn_past_the_back_of_the_bee_goes_the_short_way() {
        use std::f32::consts::PI;
        let want = -PI + 0.05;
        let mut slot = Some(Turn {
            at: (0.0, 0.0),
            heading: PI - 0.05,
        });
        let mut total = 0.0;
        let mut last = PI - 0.05;
        for _ in 0..40 {
            let h = face(&mut slot, 0.01, (0.0, 0.0), Some(want), 0.0);
            total += shortest(h - last).abs();
            last = h;
        }
        assert!(
            shortest(last - want).abs() < 1e-4,
            "she should have arrived at {want:.4}, not {last:.4}"
        );
        assert!(
            total < 0.2,
            "0.1 radians the short way, not {total:.3} the long way"
        );
    }

    /// The slew is paid in elapsed animation time, not in frames. The same
    /// slice of time split into eight frames and into eighty leaves her facing
    /// the same way, so the crowd turns at one rate on a 30 Hz machine and a
    /// 144 Hz one — which is the whole of the browser-tab argument.
    #[test]
    fn the_same_elapsed_time_turns_her_the_same_amount() {
        let run = |frames: usize| {
            let mut slot = Some(Turn {
                at: (0.0, 0.0),
                heading: 0.0,
            });
            let dt = 0.8 / frames as f32;
            let mut h = 0.0;
            for _ in 0..frames {
                h = face(&mut slot, dt, (0.0, 0.0), Some(3.0), 0.0);
            }
            h
        };
        let (slow, fast) = (run(8), run(80));
        assert!(
            shortest(slow - fast).abs() < 1e-4,
            "8 frames left her at {slow:.5}, 80 at {fast:.5}"
        );
        // And she really is mid-turn, so this is not two frozen bees agreeing.
        assert!(
            (slow - PIVOT * 0.8).abs() < 1e-4,
            "0.8 ticks at {PIVOT} rad/tick is {:.4}, not {slow:.4}",
            PIVOT * 0.8
        );
    }

    /// Nothing remembered survives a change of comb: turning the page is a
    /// different crowd standing there, not this one having walked.
    /// A waggle dancer turns right round through her return loop in
    /// `WAGGLE_RETURN` = 7 ticks — 0.90 rad a tick — and [`PIVOT`] has to be
    /// able to follow that, or the one bee on the comb whose whole signal is
    /// her body's angle would be drawn trailing her own dance.
    #[test]
    fn the_slew_can_keep_up_with_a_waggle_dancer() {
        let rate = std::f32::consts::TAU / 7.0;
        let dt = 0.1;
        let mut slot = Some(Turn {
            at: (0.0, 0.0),
            heading: 0.0,
        });
        let mut lag: f32 = 0.0;
        for i in 1..=100 {
            let want = i as f32 * dt * rate;
            let h = face(&mut slot, dt, (0.0, 0.0), Some(want), 0.0);
            lag = lag.max(shortest(want - h).abs());
        }
        assert!(
            lag < 1e-4,
            "the dancer's drawn angle trailed her dance by {lag:.4} rad"
        );
    }

    #[test]
    fn a_creature_newly_in_view_is_not_turned_toward_anything() {
        let mut slot = None;
        let h = face(&mut slot, 0.1, (3.0, 4.0), None, 1.23);
        assert_eq!(h, 1.23, "with nothing to read she takes the heading given");
        let jumped = face(&mut slot, 0.1, (20.0, 9.0), Some(-2.0), 0.0);
        assert_eq!(
            jumped, -2.0,
            "whoever is in this slot now cannot have walked that far, so nothing carries"
        );
    }
}

#[cfg(test)]
mod info_tests {
    use super::*;
    use crate::pollen::Source;
    use crate::sim::flora::Species;
    use crate::sim::interior::{CELL_UNITS, POLLEN_CELL_UNITS};

    /// The hover panel is where the comb says in words what the palette can
    /// only hint at: which flower a cell's pollen came off, how much is
    /// actually in there in grams, and how many generations of brood the comb
    /// has reared. If any of those silently stop being reported, the view goes
    /// back to being a wall of unlabelled hexagons.
    #[test]
    fn the_hover_names_the_flower_the_weight_and_the_combs_history() {
        let mut f = Frame::new();
        let ci = Frame::idx(3, 4);
        f.cells[ci] = Cell::BeeBread(POLLEN_CELL_UNITS);
        f.set_pollen(ci, Some(Source::Flower(Species::WhiteClover)));
        f.seed_cocoons(ci, 7);

        let out = cell_info(&f, 3, 4, f.cells[ci]);
        assert_eq!(out[0], "Cell (3, 4)");
        assert!(
            out[1].starts_with("Bee bread — white clover · "),
            "bee bread must name its flower: {:?}",
            out[1]
        );
        assert!(out[1].ends_with(" g"), "and weigh it: {:?}", out[1]);
        assert_eq!(out[2], "Comb used for 7 brood cycles");
    }

    /// Pollen with no recorded source (bought comb, or anything stored before
    /// the game tracked it) must say nothing rather than guess a flower.
    #[test]
    fn unrecorded_pollen_names_no_flower() {
        let mut f = Frame::new();
        let ci = Frame::idx(1, 1);
        f.cells[ci] = Cell::Pollen(POLLEN_CELL_UNITS / 2.0);
        let out = cell_info(&f, 1, 1, f.cells[ci]);
        assert!(
            out[1].starts_with("Raw pollen · "),
            "no source must mean no flower named: {:?}",
            out[1]
        );
        assert!(!out[1].contains('—'), "{:?}", out[1]);
        assert_eq!(out[2], "Comb never used for brood");
    }

    /// Sealed brood and sealed honey look alike at a glance and are the two
    /// cells it matters most not to confuse, so each must name itself.
    #[test]
    fn sealed_brood_and_sealed_honey_name_themselves_apart() {
        let mut f = Frame::new();
        let b = Frame::idx(5, 5);
        let h = Frame::idx(6, 5);
        f.cells[b] = Cell::Capped { age: 0 };
        f.cells[h] = Cell::CappedHoney(CELL_UNITS);
        assert!(
            cell_info(&f, 5, 5, f.cells[b])[1].starts_with("Capped worker brood · "),
            "{:?}",
            cell_info(&f, 5, 5, f.cells[b])[1]
        );
        assert!(
            cell_info(&f, 6, 5, f.cells[h])[1].starts_with("Capped honey · "),
            "{:?}",
            cell_info(&f, 6, 5, f.cells[h])[1]
        );
    }

    /// A patty is not a flower, and the hover should not pretend otherwise.
    #[test]
    fn a_substitute_patty_is_named_as_one() {
        let mut f = Frame::new();
        let ci = Frame::idx(2, 2);
        f.cells[ci] = Cell::BeeBread(POLLEN_CELL_UNITS);
        f.set_pollen(ci, Some(Source::Patty));
        assert!(
            cell_info(&f, 2, 2, f.cells[ci])[1]
                .starts_with("Bee bread — pollen substitute patty · "),
            "{:?}",
            cell_info(&f, 2, 2, f.cells[ci])[1]
        );
    }
}

/// Empty this cache, and say how many times it had built. For the standing
/// geometry diagnostic, which reports a cold frame and a warm one and so needs
/// to be able to put a context back into the cold.
#[cfg(test)]
pub(crate) fn forget_cache(ctx: &egui::Context) -> usize {
    ctx.data_mut(|d| {
        let n = d
            .get_temp::<CombCache>(comb_cache_id())
            .map(|c| c.stats().0)
            .unwrap_or(0);
        d.remove_temp::<CombCache>(comb_cache_id());
        n
    })
}

/// How many times this cache has had to build since the context was made.
#[cfg(test)]
pub(crate) fn cache_builds(ctx: &egui::Context) -> usize {
    ctx.data_mut(|d| {
        d.get_temp::<CombCache>(comb_cache_id())
            .map(|c| c.stats().0)
            .unwrap_or(0)
    })
}
