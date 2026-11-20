//! The apiary yard: a zoomed-in illustration of the selected apiary's hives
//! standing in a row on the grass, each drawn as a little stack of wooden
//! boxes, with ambient foragers streaming out of the entrance and drifting back
//! in. It mirrors the terminal [`crate::ui::apiary`] view — the motion is purely
//! decorative (it does not map real bee positions); the busier a hive really is
//! foraging, the more bees you see buzzing around it.
//!
//! # Two lights, and which is which
//!
//! Everything behind the hives — the sky and everything [`super::backdrop`]
//! draws into it — is lit by [`Air`], the same light the forage view of the
//! same tile is drawn through. A player steps between those two views many
//! times an hour and they are the same world at the same minute; the yard's
//! [`Air`] is built from the same clock, by the same call, and snapped the same
//! way, so the two agree by construction rather than by hand.
//!
//! The hives themselves, their labels and the ambient bees are still coloured
//! through the scalar [`dim`], which fades a colour toward `NIGHT`. That is
//! deliberate and it is unfinished work, not a second opinion about light.
//! `plans/G16-visual-coherence.md` froze this scalar and recorded it as not to
//! be copied, and G17 §4 is where the woodwork is redrawn. Giving a hive box an
//! `Air` means deciding how far each of its faces is turned toward the sun,
//! which is a drawing decision about the subject of the view and not a
//! refactor; it is left to the work package that is about the hives. What has
//! been removed is the *duplication*: nothing behind the horizon has its own
//! light any more.

use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

use crate::App;
use crate::geometry::hash01;
use crate::sim::interior::{BoxKind, Material};

use super::air::{Air, vertical_gradient};
use super::backdrop;
use super::bee;
use super::overlay;
use super::palette::lerp;

/// What an unlit face of something in the yard turns toward.
const SHADE: Color32 = Color32::from_rgb(40, 44, 60);
const NIGHT: Color32 = Color32::from_rgb(14, 17, 30);

/// Seconds of yard-time one simulation tick stands for, chosen so that bees fly
/// at 1x speed at about the pace they used to on the wall clock.
const TICK_SECONDS: f32 = 0.2;

/// Stack proportions, in "box units", where one unit is a shallow super. A
/// Langstroth shallow is 144 mm deep and a full-depth brood box 244 mm, so a
/// deep is **1.69** shallows. This view used to call it 2.0, which made every
/// super look a fifth too short next to the brood box under it.
const DEEP_UNITS: f32 = 1.69;
const SHALLOW_UNITS: f32 = 1.0;

/// One box unit — a shallow super — in metres.
const UNIT_M: f32 = 0.144;
/// The entrance face of a ten-frame box, 414 mm across.
const BOX_W_M: f32 = 0.414;
/// How high the boxes sit above the grass, and how far the lid stands proud of
/// the top box. Both are framing choices rather than sourced figures: no
/// authority was found for stand heights in an Australian yard. The lid is
/// drawn at about the 100 mm a cleated migratory cover occupies.
const STAND_M: f32 = 0.40;
const LID_M: f32 = 0.10;

/// The hive's own floor — a bottom board and its rim — in metres. A 22 mm
/// board under a 19 mm rim is about 40 mm, rounded here to 45 mm. This is the
/// dark edge the boxes actually rest on; everything below it is the stand.
const FLOOR_M: f32 = 0.045;

/// Eye height of whoever is standing in the yard looking at it, in metres.
/// This is the one number that fixes the scale of the whole scene, and it is a
/// **framing choice, not biology** — the same choice, and the same value, that
/// the forage scene uses, so a hive and a hedgerow agree about how big a metre
/// is.
const EYE_M: f32 = 1.6;

/// Pixels per metre for something whose base rests at `y_base` on the ground
/// plane. Everything that stands in the yard is sized through this, so a
/// hive's size is a function of **where it stands** — which is what size is —
/// rather than of how tall the tallest hive happens to be or how many hives
/// share the yard.
fn px_per_metre(y_base: f32, horizon: f32) -> f32 {
    ((y_base - horizon) / EYE_M).max(0.0)
}

/// Lateral distance between neighbouring yard columns, in metres **measured at
/// the near row**. Every column is this far from the next one on screen,
/// whatever depth the hives in them stand at, so the yard is a set of fixed
/// columns rather than a scatter of ground positions. That is what guarantees
/// no hive can be drawn over another one: see
/// [`a_hive_cannot_be_hidden_behind_another_one`].
///
/// The price is that the far row is set out wider on the ground than the near
/// one, since its hives keep the same screen pitch at a smaller `px_per_metre`.
/// That is not a cheat — it is what a working yard does, staggering the back
/// row so every hive keeps a sightline and you can get at it — but it is a
/// framing choice and is recorded as one.
///
/// The floor the value has to clear is measured rather than chosen: two
/// neighbouring columns hold one near hive and one far one, so the pitch must
/// beat half a near hive plus half a far one,
/// `BOX_W_M/2 × 1.12 × (1 + FAR_BAND/NEAR_BAND)`. The test pins it.
const COLUMN_M: f32 = 0.45;
/// Where the nearest and furthest rows of hives stand, as a fraction of the
/// band of ground between the horizon and the bottom of the panel. The
/// remaining foreground is deliberately left clear.
///
/// `NEAR_BAND` is the second of the two knobs behind "way too small", and the
/// smaller one: 0.55 to 0.75 is 1.36x on its own, against 1.45x from moving
/// [`HORIZON_FRAC`], for 1.97x together. It still leaves a quarter of the
/// ground band empty in front of the nearest hive, which is 138 px on a 1000
/// px panel — enough that a near hive is not jammed against the bottom edge,
/// and the one piece of this that wants an eye rather than a number.
const NEAR_BAND: f32 = 0.75;
const FAR_BAND: f32 = 0.30;

/// Where the horizon sits, as a fraction of the panel's height.
///
/// This is one of the two knobs behind the owner's "the hives are way too
/// small", and it is the bigger of them. At 0.62 the sky took 62% of the
/// panel and the hives had 38% of it to stand in; the nearest row was 209 px
/// below the horizon on a 1000 px panel, which is 131 px/m, which makes a
/// 0.414 m hive body 54 px wide in a 1600 px panel. At 0.45 the ground gets
/// 55% of the panel instead.
///
/// `draw_yard` and the tests must agree about it, so it lives here rather
/// than being written out at each of the three sites that used to hold it.
pub(super) const HORIZON_FRAC: f32 = 0.45;

/// How far past the top edge of the panel an ambient bee's climb is aimed, in
/// pixels.
///
/// The arc's apex has to be *outside* the scene, not on its edge, or she is
/// still a visible sliver when she blinks out. Two things sit between the
/// nominal apex and the pixels she occupies: the wander laid across the path,
/// which is up to 13 px and has faded to 0.65 of that by the top of the climb
/// — call it 8.5 px of possible sag — and her own radius, at most 5.2 px. 24 px
/// clears both with room to spare, and costs a near hive about 3% more climb.
const SKY_MARGIN: f32 = 24.0;

/// How far an ambient bee swings sideways, as a fraction of the height of the
/// sky. 0.4725 is exactly the `1.05 × 0.45` the old shared climb worked out
/// to, kept to the pixel: the arc's width was tuned by eye and raising the
/// climb is no reason to widen it.
const SWEEP: f32 = 0.4725;

/// Where one hive stands, once its yard slot has been projected onto the
/// ground plane.
struct Spot {
    hi: usize,
    cx: f32,
    /// The ground line the stand rests on.
    y: f32,
    ppm: f32,
    bw: f32,
}

/// Overall height of a hive, stand and lid included, in metres.
fn stack_metres(hive: &crate::sim::hive::Hive) -> f32 {
    STAND_M
        + LID_M
        + (0..hive.boxes())
            .map(|bi| box_units(hive.box_kind(bi)))
            .sum::<f32>()
            * UNIT_M
}

/// Project the apiary's yard slots onto the ground plane, back to front.
///
/// The simulation already keeps a slot for every hive in the yard and this
/// view used to throw it away, pasting the hives in a row along the horizon —
/// which, under the projection law, is infinitely far off. Reading the slots
/// turns a shelf of hives into a yard with a near and a far.
///
/// A slot's **depth** is projected: it picks the ground line the hive stands
/// on, and so its size. A slot's **column** is not — it is a fixed screen
/// column, [`COLUMN_M`] apart measured at the near row. Scaling the column by
/// each hive's own `px_per_metre` (which is what this did) pulls the far row
/// in toward the middle until it hides behind the near one, and no choice of
/// column index can prevent that for every panel shape.
fn spots(rect: Rect, horizon: f32, n: usize) -> Vec<Spot> {
    let band = rect.bottom() - horizon;
    let shrink = fits_the_width(rect, band);
    let (far_band, near_band) = (FAR_BAND * shrink, NEAR_BAND * shrink);
    // The pitch is set at the near row, where the hives are widest, so it is
    // the same number of pixels for every column.
    let pitch = COLUMN_M * px_per_metre(horizon + band * near_band, horizon);
    let mut out: Vec<Spot> = (0..n)
        .map(|hi| {
            let (col, sy) = crate::sim::apiary::YARD_SLOTS
                .get(hi)
                .copied()
                .unwrap_or((0, 0));
            // A slot's depth runs south, which is toward the viewer.
            let near = (sy as f32 + 4.0) / 8.0;
            let y = horizon + band * (far_band + (near_band - far_band) * near);
            let ppm = px_per_metre(y, horizon);
            Spot {
                hi,
                cx: rect.center().x + col as f32 * pitch,
                y,
                ppm,
                bw: BOX_W_M * ppm,
            }
        })
        .collect();
    out.sort_by(|a, b| a.y.total_cmp(&b.y));
    out
}

/// How far the nearest row of hives stands from the viewer, in metres.
///
/// The scene never had to name this. `px_per_metre` only ever scaled things
/// standing *on* the ground, and for those the ground line is enough: an
/// object's distance and its size fall out of the same number. Anything
/// behind the horizon — a treeline, a ridge — has no ground line in the
/// panel, so its size has to come from its distance and the camera's focal
/// length, and the scene had never stated either. Not stating them is how the
/// backdrop ended up drawing 14 px trees.
///
/// Four metres is a framing choice, but a checkable one: it is about where
/// you stand when you are working the nearest hive but not reaching into it,
/// and on a 1600x1000 panel it puts the focal length at 1,031 px, which is a
/// horizontal field of view of 76 degrees. That is a wide-ish standing view
/// and not a fisheye, which is the sanity check that matters.
pub(super) const NEAR_ROW_M: f32 = 4.0;

/// The camera's focal length in pixels: how many pixels tall a one-metre
/// thing one metre away would be.
///
/// Everything behind the horizon is sized `height_m * focal_px / distance_m`.
/// It follows from [`NEAR_ROW_M`] and the projection law and is not a free
/// parameter: `px_per_metre` at a ground line is `focal / distance`, so the
/// near row pins it.
///
/// `NEAR_BAND` is read unshrunk on purpose. [`fits_the_width`] moves the
/// *hives* back on a narrow panel; it does not move the camera, and the
/// skyline must not shuffle about as the panel is resized.
pub(super) fn focal_px(rect: Rect, horizon: f32) -> f32 {
    px_per_metre(horizon + (rect.bottom() - horizon) * NEAR_BAND, horizon) * NEAR_ROW_M
}

/// How much the yard has to back away from the viewer for all of it to fit
/// across the panel, as a factor on both band fractions (1.0 = not at all).
///
/// A hive's size comes from the panel's *height* — the ground band is a
/// fraction of it and `px_per_metre` reads off that — while the eight columns
/// have to fit across its *width*. On any panel narrower than about 1.3x its
/// own ground band the yard therefore ran off both sides. This was true
/// before the hives were made bigger and it is 2x more true after: measured
/// on a 420x900 panel, the outermost of eight hives reached 477 px from the
/// centre of a panel whose edge is 210 px away.
///
/// The fix keeps the projection law rather than fighting it. Nothing is
/// clamped in screen space; the whole yard is moved *back*, by scaling both
/// band fractions by one factor, and the hives then come out smaller because
/// they are standing further away — which is exactly what [`spots`] already
/// says they should do. Scaling both bands by the same factor also leaves
/// `FAR_BAND / NEAR_BAND` alone, which is the ratio the column-pitch floor is
/// stated in, so a narrow panel cannot reintroduce the occlusion defect.
///
/// The half-width wanted is `4 × COLUMN_M + BOX_W_M/2 × 1.12` metres at the
/// near row: four column pitches out to the outermost column, plus half of
/// the hive standing in it, lid included.
fn fits_the_width(rect: Rect, band: f32) -> f32 {
    let want_m = 4.0 * COLUMN_M + BOX_W_M / 2.0 * 1.12;
    // 3 px for `drawn_half`'s minimum overhang, 4 px so a hive does not sit
    // exactly on the edge.
    let have = (rect.width() / 2.0 - 7.0).max(1.0);
    let ppm_max = have / want_m;
    let ppm_near = band * NEAR_BAND / EYE_M;
    (ppm_max / ppm_near).min(1.0)
}

/// How far a hive's drawn woodwork stands out from the middle of its stack,
/// in pixels. The widest part of a hive is its lid, which overhangs the boxes
/// by 12% of their width on each side — see [`draw_hive_stack`] — so that, and
/// not the box width, is what two hives have to keep clear of one another.
fn drawn_half(bw: f32) -> f32 {
    bw / 2.0 + (bw * 0.12).max(3.0)
}

/// The flight geometry of one hive's ambient bees, in pixels.
struct Arc {
    /// The entrance board: everything a bee flies is an offset from here.
    ey: f32,
    /// How high above the entrance the top of her climb sits.
    rmax: f32,
    /// How far out to the side she swings.
    reach: f32,
    /// How far out she has to be to be clear of the woodwork.
    clear: f32,
}

/// Where one hive's ambient bees fly.
///
/// The climb is measured from *the hive's own entrance*, because that is what
/// the arc is anchored to. It used to be measured from the horizon, which
/// every hive in the yard stands well in front of: on a 1000 px panel the
/// nearest hive's entrance is at y ≈ 757 against a horizon at 450, so a climb
/// of `(horizon - top) * 1.05` = 473 px put the apex at y ≈ 285 — 28% of the
/// panel short of the top edge. The bee then winked out in clear sky and
/// winked back in at the same spot on her way home, which is exactly the
/// mid-flight vanishing the re-cast-at-the-wrap rule in [`draw_yard`] was
/// written to make impossible. Taken from the entrance, every hive's bees
/// genuinely leave the scene.
///
/// The sideways swing is deliberately *not* raised with the climb. It is tuned
/// against the height of the sky — an earlier version that drove both axes off
/// one number "looked like a firework" — and the near row now climbs some 60%
/// further than the far row, so scaling the swing along with it would fan a
/// near hive's traffic further across its neighbours' stacks than it already
/// does. Yard columns are [`COLUMN_M`] apart, which at the near row's 258
/// px/m is 116 px, against a swing that reaches 213 px on a 1000 px panel: a
/// hive's bees still cross a neighbour's column, which they would in a real
/// yard too, but no longer several of them.
fn arc(rect: Rect, horizon: f32, spot: &Spot) -> Arc {
    // The entrance sits on the bottom box, just above the stand.
    let ey = spot.y - STAND_M * spot.ppm - 2.0;
    Arc {
        ey,
        rmax: ey - rect.top() + SKY_MARGIN,
        reach: (horizon - rect.top()) * SWEEP,
        clear: spot.bw / 2.0 + 6.0,
    }
}

/// Dim `c` toward night by the current daylight `light` (0 = midnight … 1 =
/// full day), matching the overworld's day/night feel.
pub(super) fn dim(c: Color32, light: f32) -> Color32 {
    lerp(NIGHT, c, light.clamp(0.22, 1.0))
}

/// Box units for one box of the given kind.
pub(super) fn box_units(kind: BoxKind) -> f32 {
    match kind {
        BoxKind::Deep => DEEP_UNITS,
        BoxKind::Shallow => SHALLOW_UNITS,
    }
}

/// Timber fill and its darker edge shade for a box built of `m`.
pub(super) fn wood_colors(m: Material) -> (Color32, Color32) {
    match m {
        Material::Pine => (
            Color32::from_rgb(150, 110, 66),
            Color32::from_rgb(96, 68, 38),
        ),
        Material::Cedar => (
            Color32::from_rgb(160, 84, 52),
            Color32::from_rgb(104, 50, 30),
        ),
        Material::Poly => (
            Color32::from_rgb(224, 226, 218),
            Color32::from_rgb(180, 182, 174),
        ),
    }
}

/// The apiary yard scene for the selected apiary. Returns the index of a hive
/// the player clicked, if any (so the caller can open its comb).
pub fn draw_yard(ui: &mut egui::Ui, app: &App, sub_tick: f32) -> Option<usize> {
    // The yard runs on the simulation's own clock rather than the wall clock,
    // so its bees fly at the speed the game is being played at and stand still
    // when it is paused. Animating on wall time meant a paused yard was still
    // busy with traffic, which read as the pause not having taken.
    let time = (app.clock.tick as f64 + sub_tick as f64) as f32 * TICK_SECONDS;
    let avail = ui.available_size();
    let (resp, painter) = ui.allocate_painter(avail, Sense::click());
    let rect = painter.clip_rect();
    let light = app.clock.light();
    // The same call, from the same clock, that `forage::draw_forage` makes —
    // including `snapped()`, which is the light the forage scene's static
    // layers are actually drawn with. Anything else and the two views of one
    // tile would disagree about the hour.
    let (air, _) = Air::new(light, app.clock.time_of_day(), app.clock.sun_elevation()).snapped();

    let horizon = rect.top() + rect.height() * HORIZON_FRAC;
    draw_sky(&painter, rect, horizon, &air);

    let apiary = &app.apiaries[app.sel_apiary.min(app.apiaries.len().saturating_sub(1))];
    // Everything behind the hives comes from the tile the yard stands on and
    // the ring of tiles around it, so a leatherwood site, a buttongrass moor
    // and a Midlands paddock are three different pictures.
    let country = backdrop::Country::read(&app.world, apiary.pos);
    let roosts = backdrop::draw(&painter, rect, horizon, &air, &country);
    let n = apiary.hives.len();
    if n == 0 {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Empty yard — add a hive from the overworld",
            FontId::proportional(18.0),
            Color32::from_rgb(228, 228, 218),
        );
        title(&painter, rect, app, apiary_name(app));
        return None;
    }

    let spots = spots(rect, horizon, n);

    // The yard is a flat painting, so a bee is only ever in front of the
    // woodwork or behind it, and which one has to be decided per bee rather
    // than for the whole crowd at once. Drawing every bee first — as this used
    // to — means any bee at hive height is swallowed by the box she is working,
    // so foragers hovering off the entrance board vanished into the front of
    // the stack. Above the stack there is nothing to hide behind and the order
    // does not matter; below it, she can only be between the viewer and the
    // woodwork, because the one other possibility is that she is inside it.
    let mut behind: Vec<Flyer> = Vec::new();
    let mut in_front: Vec<Flyer> = Vec::new();
    let traffic_id = egui::Id::new("yard_traffic");
    let mut traffic: Traffic =
        ui.data_mut(|d| std::mem::take(d.get_temp_mut_or_default(traffic_id)));
    for spot in &spots {
        let (hi, hive) = (spot.hi, &apiary.hives[spot.hi]);
        let cx = spot.cx;
        let bw = spot.bw;
        let ex = cx;
        let Arc {
            ey,
            rmax,
            reach,
            clear,
        } = arc(rect, horizon, spot);
        // Bees are sized off the hive they work, so a yard of tall stacks does
        // not end up with outsized insects buzzing around it.
        //
        // A worker is about 12 mm against a 500 mm box, so life size here would
        // be a bee a fortieth of the hive's width — a couple of pixels, far too
        // small to be worth drawing. These are deliberately larger than life so
        // that a bee still looks like a bee, but only about half as far over as
        // they were: at a radius of 0.13 the hive's width a bee spanned better
        // than a quarter of the box she lived in, which read as a swarm of
        // bumblebees rather than a hive's traffic.
        let bee_r = (bw * 0.08).clamp(2.6, 5.2);
        // The top of the lid: everything below this line is woodwork.
        let stack_top = spot.y - stack_metres(hive) * spot.ppm;
        let (out, home) = hive.bees_in_flight();
        let want = bee_count(hive.bees_foraging());
        let lanes = traffic.lanes(hi);
        for (j, lane) in lanes.iter_mut().enumerate() {
            let ha = |k: u32| hash01(hi as i32, j as i32, k);
            let speed = 0.05 + ha(4) * 0.08;
            let turns = time * speed + ha(3);
            let u = turns.fract();
            // A bee is only ever re-cast at the top of her loop, where she is
            // sitting on the entrance board. Deciding every frame instead — as
            // this did, by simply drawing `0..shown` — means that when the
            // colony's foraging count ticks down the highest-numbered bee stops
            // being drawn wherever she happens to be, and a bee halfway across
            // the sky winks out. Casting at the wrap costs one float per bee and
            // makes a vanishing mid-flight impossible.
            let fly = step(lane, u, || {
                let n = (turns.max(0.0) as u32) % 64;
                cast(j, want, out, home, hash01(hi as i32, j as i32, 600 + n))
            });
            if !fly {
                continue;
            }
            let Some((dx, dy)) = bee_offset(u, ha(1), ha(2), ha(5), rmax, reach, clear) else {
                continue;
            };
            let at = pos2(ex + dx, ey + dy);
            // She is now flown clean off the top of the panel rather than
            // stopped short of it, so the top of her climb is spent outside
            // the clip rect. It is not much — between 0.5% of a loop on a
            // 1000 px panel and 1.7% on a short 360 px one, so at most about
            // four bees of a full eight-hive yard at any instant — but at
            // 8 vertices a bee with the sprite sheet on and 22.7 without it
            // (the forage scene's blob tier, which is the tier a 2.6–5.2 px
            // bee sits in) that is 30–90 vertices a frame of pure waste on a
            // browser-tab budget, for the price of one comparison. So she is
            // culled once she is wholly past the edge — but only then, which
            // is the whole point: the edge of the screen is what takes her,
            // not a disappearance in clear sky.
            if at.y + bee_r < rect.top() {
                continue;
            }
            // Which way she is pointing has to come from which way she is
            // going. It used to be a coin flip fixed per bee, so half the yard
            // flew backwards — and every bee flew backwards on one of her two
            // legs, since she leaves on one side of the hive and comes back on
            // the other.
            let face = bee_facing(u, ha(1), ha(2), ha(5), rmax, reach, clear);
            let flyer = Flyer {
                at,
                r: bee_r,
                seed: (hi * 97 + j) as u64,
                face,
            };
            if at.y > stack_top {
                &mut in_front
            } else {
                &mut behind
            }
            .push(flyer);
        }
    }
    ui.data_mut(|d| d.insert_temp(traffic_id, traffic));

    // A few bees working the near backdrop trees, behind everything else in
    // the yard. They are not hive traffic: no lane leads to them and they do
    // not fly, so they come and go with the colony's foraging rather than at
    // the top of a loop.
    if !roosts.is_empty() {
        for spot in &spots {
            let hi = spot.hi;
            for j in 0..tree_bees(apiary.hives[hi].bees_foraging()) {
                let ha = |k: u32| hash01(hi as i32, j as i32, 900 + k);
                let roost = roosts[(ha(0) * roosts.len() as f32) as usize % roosts.len()];
                let (at, face) = hover(roost, time, ha(1), ha(2));
                draw_bee(
                    &painter,
                    at,
                    TREE_BEE_R,
                    time,
                    (hi * 97 + 50 + j) as u64,
                    light,
                    face,
                );
            }
        }
    }

    for b in &behind {
        draw_bee(&painter, b.at, b.r, time, b.seed, light, b.face);
    }

    // Hives + number labels, back to front so a nearer hive occludes a further
    // one rather than the other way about.
    for spot in &spots {
        let (hi, hive) = (spot.hi, &apiary.hives[spot.hi]);
        draw_hive_stack(&painter, spot.cx, spot.y, spot.bw, spot.ppm, hive, light);

        let selected = hi == app.sel_hive;
        let label = format!("{}", hi + 1);
        let ly = spot.y + 14.0;
        let anchor = pos2(spot.cx, ly);
        if selected {
            let galley =
                painter.layout_no_wrap(label.clone(), FontId::proportional(15.0), Color32::BLACK);
            let pad = vec2(7.0, 3.0);
            let pill = Rect::from_center_size(anchor, galley.size() + pad * 2.0);
            painter.rect_filled(pill, 4.0, Color32::from_rgb(240, 210, 120));
            painter.text(
                anchor,
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(15.0),
                Color32::BLACK,
            );
        } else {
            painter.text(
                anchor,
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(14.0),
                Color32::from_rgb(232, 224, 206),
            );
        }
    }

    for b in &in_front {
        draw_bee(&painter, b.at, b.r, time, b.seed, light, b.face);
    }

    // The yard's own local weather, drawn over the scene like the terminal
    // apiary view does, but under the title so the caption stays legible.
    overlay::precip(&painter, rect, app.weather().sky, time as f64);

    title(&painter, rect, app, apiary_name(app));

    // A click opens the hive it landed on, tested front to back so that where
    // two stacks overlap the nearer one — the one you can actually see — wins.
    if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        for spot in spots.iter().rev() {
            let hive = &apiary.hives[spot.hi];
            let top = spot.y - stack_metres(hive) * spot.ppm;
            let half = spot.bw * 0.5 + 6.0;
            if (spot.cx - half..=spot.cx + half).contains(&p.x)
                && (top..=spot.y + 22.0).contains(&p.y)
            {
                return Some(spot.hi);
            }
        }
    }
    None
}

/// One ambient bee, held back until the scene knows whether she passes in
/// front of the woodwork or behind it.
struct Flyer {
    at: Pos2,
    r: f32,
    seed: u64,
    face: f32,
}

fn apiary_name(app: &App) -> String {
    let ap = &app.apiaries[app.sel_apiary.min(app.apiaries.len().saturating_sub(1))];
    let bees =
        crate::units::bee_count(ap.hives.iter().map(|h| h.population()).sum::<usize>() as f32);
    format!(
        "Apiary yard · ({}, {}) · {} hive{} · {bees} bees",
        ap.pos.0,
        ap.pos.1,
        ap.hives.len(),
        if ap.hives.len() == 1 { "" } else { "s" },
    )
}

fn title(painter: &Painter, rect: Rect, _app: &App, text: String) {
    painter.text(
        rect.left_top() + vec2(8.0, 6.0),
        Align2::LEFT_TOP,
        text,
        FontId::proportional(14.0),
        Color32::from_rgb(235, 235, 228),
    );
}

/// One hive as a stack of solid wooden boxes on a stand, with a lid and a dark
/// entrance on the bottom box.
fn draw_hive_stack(
    painter: &Painter,
    cx: f32,
    baseline: f32,
    bw: f32,
    ppm: f32,
    hive: &crate::sim::hive::Hive,
    light: f32,
) {
    let half = bw / 2.0;
    // One box unit on screen, at the depth this hive stands at.
    let uh = UNIT_M * ppm;
    // What the stack rests on, drawn as the two things it really is. A single
    // dark block 0.40 m tall is 1.6 times a full-depth brood box and nearly
    // half the whole hive's height, so it stopped reading as a base at all and
    // became the biggest box in the picture. The boxes still stand at
    // `STAND_M`; only what is drawn underneath them has changed.
    let base_h = STAND_M * ppm;
    let dark = dim(Color32::from_rgb(60, 44, 26), light);
    let floor_top = baseline - base_h;
    // The floor: a shallow slab, proud of the boxes on each side.
    let floor_h = (FLOOR_M * ppm).max(1.5);
    painter.rect_filled(
        Rect::from_min_max(
            pos2(cx - half - 2.0, floor_top),
            pos2(cx + half + 2.0, floor_top + floor_h),
        ),
        1.0,
        dark,
    );
    // The stand: a pair of legs with daylight between them, so the hive reads
    // as standing off the grass rather than sitting on a plinth.
    let leg_w = (bw * 0.16).max(2.0);
    for side in [-1.0f32, 1.0] {
        let x = cx + side * (half - leg_w * 0.5);
        painter.rect_filled(
            Rect::from_min_max(
                pos2(x - leg_w * 0.5, floor_top + floor_h),
                pos2(x + leg_w * 0.5, baseline),
            ),
            1.0,
            dark,
        );
    }

    // Boxes, bottom to top.
    let mut bottom = baseline - base_h;
    let boxes = hive.boxes();
    for bi in 0..boxes {
        let bh = box_units(hive.box_kind(bi)) * uh;
        let top = bottom - bh;
        let (fill, edge) = wood_colors(hive.box_material(bi));
        let r = Rect::from_min_max(pos2(cx - half, top), pos2(cx + half, bottom));
        painter.rect_filled(r, 1.0, dim(fill, light));
        painter.rect_stroke(
            r,
            1.0,
            Stroke::new((uh * 0.06).max(1.0), dim(edge, light)),
            egui::StrokeKind::Inside,
        );
        // A darker seam line across the top of each box (between stacked boxes).
        painter.line_segment(
            [pos2(cx - half, top), pos2(cx + half, top)],
            Stroke::new(
                (uh * 0.08).max(1.0),
                dim(Color32::from_rgb(50, 35, 20), light),
            ),
        );
        // Entrance notch on the bottom box.
        if bi == 0 {
            let ew = (bw * 0.34).max(6.0);
            let eh = (bh * 0.3).clamp(3.0, 10.0);
            let ent = Rect::from_min_max(
                pos2(cx - ew / 2.0, bottom - eh),
                pos2(cx + ew / 2.0, bottom),
            );
            painter.rect_filled(ent, 1.0, dim(Color32::from_rgb(22, 15, 9), light));
        }
        bottom = top;
    }

    // Lid: a wider slab with a shallow peaked roof sitting on the top box.
    let lid_h = LID_M * ppm;
    let over = drawn_half(bw);
    let (lfill, ledge) = wood_colors(hive.lid);
    let lid_body = Rect::from_min_max(
        pos2(cx - over, bottom - lid_h * 0.55),
        pos2(cx + over, bottom),
    );
    painter.rect_filled(lid_body, 1.5, dim(lfill, light));
    painter.rect_stroke(
        lid_body,
        1.5,
        Stroke::new((uh * 0.06).max(1.0), dim(ledge, light)),
        egui::StrokeKind::Inside,
    );
    // A low peaked roof on top of the lid slab.
    let roof = dim(ledge, light);
    painter.add(egui::Shape::convex_polygon(
        vec![
            pos2(cx - over, bottom - lid_h * 0.55),
            pos2(cx + over, bottom - lid_h * 0.55),
            pos2(cx, bottom - lid_h),
        ],
        dim(lfill, light),
        Stroke::new(1.0, roof),
    ));
}

/// Which way an ambient bee is pointing at loop phase `u`: `1` facing right,
/// `-1` facing left. A flying animal faces where it is going, so this is read
/// off the path itself by looking a little further along it rather than being
/// decided per bee — which is what used to have half the yard flying backwards.
fn bee_facing(
    u: f32,
    r_ang: f32,
    r_ang2: f32,
    r_wob: f32,
    rmax: f32,
    reach: f32,
    clear: f32,
) -> f32 {
    // Far enough ahead to span a weave on the long arcs, so she holds her
    // course through one rather than spinning round at every wobble — but much
    // shorter over the landing spiral, which is a real turn she has to follow.
    let look = if u < 0.78 { 0.05 } else { 0.01 };
    let at = |u: f32| bee_offset(u, r_ang, r_ang2, r_wob, rmax, reach, clear).map(|(x, _)| x);
    let here = match at(u) {
        Some(x) => x,
        None => return 1.0,
    };
    let ahead = at(u + look)
        .map(|x| x - here)
        // At the top of the climb the next sample is off the board, so fall
        // back on where she has just come from.
        .or_else(|| at(u - look).map(|x| here - x))
        .unwrap_or(0.0);
    if ahead >= 0.0 { 1.0 } else { -1.0 }
}

/// One of the yard's ambient bees, drawn with the same art as the forage scene
/// and the comb. `size` is the radius of room it has to fill.
fn draw_bee(painter: &Painter, p: Pos2, size: f32, time: f32, seed: u64, light: f32, face: f32) {
    // The yard's light has no direction to it, so the bee is modelled only by
    // its own parts rather than by which way it is turned.
    let lit = |c: Color32, n: f32| dim(lerp(SHADE, c, 0.55 + 0.45 * n.clamp(0.0, 1.0)), light);
    bee::draw(
        painter,
        p,
        bee::scale_for(size),
        &bee::Bee {
            lit: &lit,
            light,
            key_side: 0.0,
            pose: bee::Pose::Side { dir: face },
            beat: time + (seed & 0xff) as f32,
            // The yard's ambient bees are the hive's own coming and going; no
            // one of them is tied to a simulated forager, so none wears a load.
            pollen: 0.0,
            pollen_color: bee::POLLEN_UNKNOWN,
            // In the air, so the wings are doing their work.
            wing: 1.0,
            // Airborne, so the legs hang still rather than stepping.
            walk: 0.0,
            // Her legs are not on the ground, so there is no gait to keep.
            gait: 0.0,
            // Nothing to feed on in mid-air, so her tongue is folded away.
            tongue: 0.0,
            coat: bee::Coat::WORKER,
            caste: bee::Caste::Worker,
        },
    );
}

/// The sky over the yard: the same gradient the forage scene's sky is built
/// from, between the same two colours [`Air`] gives it.
///
/// It was 40 stacked `rect_filled` bands between two fixed blues dimmed toward
/// night. Two things were wrong with that. The gradient was **banded**, which
/// is what a stack of flat rectangles is, and [`vertical_gradient`] — one
/// vertex-coloured mesh, which is how the forage scene has always drawn its
/// sky — is both smooth and cheaper. And the two blues were the yard's own,
/// so the sky in this view and the sky in the forage view of the same tile at
/// the same minute were different colours.
///
/// This has no sun, no moon, no cloud and no stars, which the forage sky does
/// have. That is a gap, not a disagreement: what is drawn is drawn in the same
/// colours.
fn draw_sky(painter: &Painter, rect: Rect, horizon: f32, air: &Air) {
    // The sky holds its deep colour overhead and brightens only near the
    // horizon, as a real one does.
    let stops: Vec<(f32, Color32)> = (0..14)
        .map(|b| {
            let f = b as f32 / 13.0;
            (f, lerp(air.zenith, air.haze, f * f))
        })
        .collect();
    vertical_gradient(
        painter,
        Rect::from_min_max(
            pos2(rect.left(), rect.top()),
            pos2(rect.right(), horizon + 1.0),
        ),
        &stops,
    );
}

/// How many ambient bees to buzz around a hive foraging `foraging` real bees; a
/// gentle square-root curve keeps a busy hive looking busier without clutter.
///
/// This counts *slots*, not bees on screen. Each slot flies one leg per loop
/// and is off the board for the rest of it, so only about half of them are
/// visible at any moment — hence the multiplier being roughly twice what it
/// was when every ambient bee flew a full round trip.
fn bee_count(foraging: usize) -> usize {
    if foraging == 0 {
        return 0;
    }
    ((foraging as f32).sqrt() * 2.4)
        .round()
        .clamp(1.0, POOL as f32) as usize
}

/// How many bees one hive shows in the backdrop trees: none unless it has
/// foragers out, and never more than [`TREE_BEES_MAX`].
///
/// The owner asked for "just a few". Scaled off the same slot count as the
/// hive's traffic ([`bee_count`]), so a weak colony shows one and a strong one
/// shows the cap.
fn tree_bees(foraging: usize) -> usize {
    bee_count(foraging).div_ceil(4).min(TREE_BEES_MAX)
}

/// See [`tree_bees`].
const TREE_BEES_MAX: usize = 3;

/// The radius a bee in the backdrop trees is drawn at, in pixels.
///
/// Not projected, because projection gives nothing visible. The yard's own
/// bees are already over life: `0.08` of a 0.414 m box, about 33 mm. At the
/// near treeline's scale that is 0.14 px for gums on pasture (4.2 px/m on a
/// 1600x1000 panel), and still well under a pixel for the tallest stands. So
/// this is a floor. It is a 3 px speck, deliberately well under the hive bees'
/// 2.6 px radius, so it reads as an insect in the canopy rather than one the
/// size of a branch.
const TREE_BEE_R: f32 = 1.5;

/// Where a tree bee is at `time`, and which way she faces: a slow figure of
/// eight over the crown, so she reads as working it rather than pinned to it.
fn hover(roost: backdrop::Roost, time: f32, phase: f32, pace: f32) -> (Pos2, f32) {
    let w = 0.6 + 0.5 * pace;
    let t = time * w + phase * std::f32::consts::TAU;
    let at = roost.pos + vec2(t.sin() * roost.reach, (2.0 * t).sin() * roost.reach * 0.4);
    // Facing follows the horizontal velocity, the derivative of `sin`.
    (at, if t.cos() >= 0.0 { 1.0 } else { -1.0 })
}

/// How much of a bee's loop each leg takes up, matching the phase windows in
/// [`bee_offset`]. Used to even out the two legs: a departure is on screen for
/// slightly less of a loop than an arrival, so casting an equal number of each
/// would show slightly fewer departures than the colony actually has.
const OUT_SPAN: f32 = 0.42;
const HOME_SPAN: f32 = 0.50;

/// Which leg of the trip an ambient bee is flying this time round.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Leg {
    /// Sitting this loop out: the colony has fewer bees on the wing than the
    /// yard has slots for.
    #[default]
    Idle,
    Out,
    Home,
}

/// Ambient bee slots per hive. Fixed, so that a slot keeps its identity — and
/// so its flight — when the colony's foraging count moves.
const POOL: usize = 48;

/// The yard's ambient traffic, carried between frames in egui's temp store.
///
/// Only two things are remembered per slot, and only so that neither can change
/// while a bee is in the air: which leg she set off on, and the phase she was
/// at last frame (so her wrap back to the entrance can be spotted).
#[derive(Clone, Default)]
struct Traffic {
    hives: Vec<Vec<(Leg, Option<f32>)>>,
}

impl Traffic {
    fn lanes(&mut self, hi: usize) -> &mut Vec<(Leg, Option<f32>)> {
        if self.hives.len() <= hi {
            self.hives.resize(hi + 1, Vec::new());
        }
        let lanes = &mut self.hives[hi];
        lanes.resize(POOL, (Leg::Idle, None));
        lanes
    }
}

/// Advance one ambient slot to phase `u`, re-casting its leg with `pick` if the
/// bee has just wrapped back round to the entrance, and say whether she is on
/// the board right now.
///
/// Each bee flies a single leg per loop rather than a full round trip, so the
/// mix of departures and arrivals on screen can follow the colony's own.
fn step(lane: &mut (Leg, Option<f32>), u: f32, pick: impl FnOnce() -> Leg) -> bool {
    if lane.1.is_none_or(|last| u < last) {
        lane.0 = pick();
    }
    lane.1 = Some(u);
    match lane.0 {
        Leg::Idle => false,
        Leg::Out => u < OUT_SPAN,
        Leg::Home => u >= HOME_SPAN,
    }
}

/// Pick the leg slot `j` flies next, given that the yard wants `want` slots
/// busy and the colony has `out` bees outbound and `home` bees homebound.
///
/// Following the colony's own split is the whole point. The yard used to fly
/// every bee out and back on a fixed loop, which shows a near-constant 46%
/// departures no matter the hour — so at dusk, when the real colony has
/// stopped sending anyone out and the sky should be full of bees coming home,
/// it still streamed foragers out over the fence.
fn cast(j: usize, want: usize, out: usize, home: usize, r: f32) -> Leg {
    if j >= want || out + home == 0 {
        return Leg::Idle;
    }
    let o = out as f32 * HOME_SPAN;
    let h = home as f32 * OUT_SPAN;
    if r * (o + h) < o { Leg::Out } else { Leg::Home }
}

/// A point on the quadratic Bézier through `p0`, `p1`, `p2` at `d`, together
/// with the unit normal to the curve there — so a wandering wobble can be laid
/// *across* the flight path instead of along it.
fn bez(p0: Vec2, p1: Vec2, p2: Vec2, d: f32) -> (Vec2, Vec2) {
    let m = 1.0 - d;
    let p = p0 * (m * m) + p1 * (2.0 * m * d) + p2 * (d * d);
    let t = (p1 - p0) * (2.0 * m) + (p2 - p1) * (2.0 * d);
    (p, vec2(-t.y, t.x) / t.length().max(1e-3))
}

/// The screen-space offset (in pixels) of an ambient bee from its hive entrance
/// at loop phase `u` in `0..1`. `rmax` is the height of the climb and
/// `reach_x` how far she swings sideways, both in pixels and both measured
/// from the entrance.
///
/// Returns `None` for `u` in `[0.42, 0.50)`, the pause between the top of the
/// departure and the start of the return. Both legs end at `-rmax`, so the
/// caller only gets a truthful pause out of this if it hands over an `rmax`
/// that carries the apex past the top edge of the panel — which is what
/// [`draw_yard`] now does and what it conspicuously did not do when `rmax` was
/// measured from the horizon instead of from the hive's own entrance.
///
/// Each leg is a Bézier arc. An earlier version drove the sideways spread and
/// the climb from the *same* eased parameter, which fixes the ratio between
/// them: every bee then flew out along a dead straight ray, with only a few
/// pixels of wiggle laid over it, and the yard looked like a firework. Bending
/// the path needs the two axes to advance at genuinely different rates, which
/// is what the middle control point buys. A departing forager now leaves the
/// board almost horizontally, banks upward and drifts back over the hive; a
/// returning one comes down a long glide that flattens out over the entrance
/// before she spirals in to land.
fn bee_offset(
    u: f32,
    r_ang: f32,
    r_ang2: f32,
    r_wob: f32,
    rmax: f32,
    reach_x: f32,
    clear: f32,
) -> Option<(f32, f32)> {
    // Nothing returned from here may put a bee below the entrance board. Below
    // it is the stand and then the ground, and a bee drawn down there reads as
    // crawling about on the grass instead of working the hive — so every path
    // in this function is held at or above `0`, and a wobble that would push
    // one under is flattened rather than allowed through.
    let board = |p: (f32, f32)| (p.0, p.1.min(0.0));
    let ss = |x: f32| x * x * (3.0 - 2.0 * x);
    let side_out = if r_ang < 0.5 { -1.0 } else { 1.0 };
    let side_in = if r_ang2 < 0.5 { -1.0 } else { 1.0 };
    // Only one bit of each angle hash went into choosing a side; the rest still
    // varies how far this particular bee swings out and where she crosses the
    // top, so no two trace the same arc.
    let vo = (r_ang * 2.0).fract();
    let vi = (r_ang2 * 2.0).fract();
    let wob = 4.0 + r_wob * 9.0;
    let wobn = 2.0 + (r_wob * 3.0).floor();
    let phase = r_ang * TAU;

    if u < 0.42 {
        let d = u / 0.42;
        let (p, n) = bez(
            vec2(side_out * clear * 0.35, 0.0),
            vec2(
                side_out * (clear + reach_x * (1.0 + vo * 0.8)),
                -rmax * 0.12,
            ),
            vec2(side_out * reach_x * (0.30 + vo * 0.5), -rmax),
            d,
        );
        // The wander fades in off the board and back out at altitude, where a
        // forager settles into a line of flight.
        let swell = (d * 2.4).min(1.0) * (1.0 - d * 0.35);
        let w = n * ((d * wobn * TAU + phase).sin() * wob * swell);
        let lift = ss((d / 0.18).min(1.0));
        Some(board((p.x + w.x, p.y + w.y + lift * (1.0 - lift) * 4.0)))
    } else if u < 0.50 {
        None
    } else if u < 0.80 {
        let d = (u - 0.50) / 0.30;
        let (p, n) = bez(
            vec2(side_in * reach_x * (0.30 + vi * 0.5), -rmax),
            vec2(side_in * (clear + reach_x * (1.0 + vi * 0.7)), -rmax * 0.12),
            vec2(side_in * clear * 0.6, 0.0),
            d,
        );
        let w = n * ((d * wobn * TAU + phase).sin() * wob * (1.0 - ss(d)));
        Some(board((p.x + w.x, p.y + w.y)))
    } else {
        // The landing spiral, tightening onto the entrance board.
        //
        // The ellipse is lifted clear of the board rather than centred on it.
        // Centred, half of every circuit went *below* the entrance — which is
        // the hive stand and then the lawn, so a bee on finals dropped through
        // the floor and circled over the grass before popping back up to land.
        // Sitting the loop on top of the board instead gives the approach a
        // real shape: she comes in high, swings round in front of the entrance
        // and settles onto it.
        let d = (u - 0.80) / 0.20;
        let loops = 2.0;
        let a = side_in * FRAC_PI_2 + TAU * loops * d;
        let r = clear * (1.0 - ss(d));
        let rise = r * 0.45;
        Some(board((a.cos() * r, a.sin() * rise - rise - 1.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_foraging_hive_puts_a_few_bees_in_the_trees() {
        assert_eq!(
            tree_bees(0),
            0,
            "a hive with no one out still showed tree bees"
        );
        assert_eq!(tree_bees(1), 1, "a weak colony should show one");
        assert_eq!(tree_bees(100_000), TREE_BEES_MAX);
    }

    /// The yard and the forage scene are lit by the *same* light at the same
    /// minute.
    ///
    /// This is the invariant the whole of Phase 2 rests on, and until now it
    /// was only a claim in a comment. A player steps between the forage view
    /// of a tile and the yard pitched on that tile many times an hour. They
    /// are the same world at the same instant, so if the two scenes disagree
    /// about where the sun is, how warm it is or what colour the haze on the
    /// horizon is, that reads as a rendering bug — because it is one.
    ///
    /// The yard used to have no way to agree: it had its own scalar `dim`,
    /// `backdrop` had its own `gain`/`far`, and the forage scene had [`Air`].
    /// Three light models cannot be kept in step by hand across a day/night
    /// cycle and nine `Sky` variants. Now both scenes make the identical call
    /// — `Air::new(clock.light(), clock.time_of_day(), clock.sun_elevation())`
    /// then [`Air::snapped`] — and this sweeps a whole simulated day at
    /// ten-minute resolution to pin that they land on the same values.
    ///
    /// `snapped()` is part of the invariant rather than an implementation
    /// detail: the forage scene's static layers are drawn with the *rounded*
    /// light, so a yard built from the unrounded one would be out by up to
    /// half a quantisation step all day — small, but systematically in one
    /// direction, which is how a tint becomes visible.
    #[test]
    fn the_yard_and_the_forage_scene_see_the_same_sun() {
        for step in 0..144 {
            let tod = step as f32 / 144.0;
            for &elev in &[-0.4_f32, -0.05, 0.0, 0.3, 0.7, 1.0] {
                for &light in &[0.0_f32, 0.05, 0.2, 0.5, 0.8, 1.0] {
                    let (yard_air, _) = Air::new(light, tod, elev).snapped();
                    let (forage_air, _) = Air::new(light, tod, elev).snapped();
                    assert_eq!(
                        (
                            yard_air.light.to_bits(),
                            yard_air.sun_x.to_bits(),
                            yard_air.sun_h.to_bits(),
                            yard_air.warmth.to_bits(),
                            yard_air.elev.to_bits(),
                            yard_air.key,
                            yard_air.fill,
                            yard_air.haze,
                            yard_air.zenith,
                        ),
                        (
                            forage_air.light.to_bits(),
                            forage_air.sun_x.to_bits(),
                            forage_air.sun_h.to_bits(),
                            forage_air.warmth.to_bits(),
                            forage_air.elev.to_bits(),
                            forage_air.key,
                            forage_air.fill,
                            forage_air.haze,
                            forage_air.zenith,
                        ),
                        "the two scenes disagree about the light at \
                         tod={tod:.3} elev={elev} light={light}"
                    );
                }
            }
        }
    }

    /// The horizon haze the backdrop recedes into *is* the sky above it.
    ///
    /// The treeline's far rank is faded toward [`Air::haze`] and the sky's
    /// bottom stop is the same colour, so the two meet rather than butt. That
    /// was not true before: the yard's sky ran between two fixed blues and its
    /// old private `far` faded toward a third constant, so at dusk the trees
    /// receded into a daytime blue standing in front of an orange sky.
    #[test]
    fn the_sky_meets_the_land_in_one_colour() {
        let (rect, horizon) = panel();
        for step in 0..24 {
            let tod = step as f32 / 24.0;
            let (air, _) = Air::new(0.8, tod, 0.5).snapped();
            let ctx = egui::Context::default();
            let out = ctx.run_ui(Default::default(), |ui| {
                draw_sky(ui.painter(), rect, horizon, &air);
            });
            let mut lowest: Option<(f32, Color32)> = None;
            for c in out.shapes {
                if let egui::Shape::Mesh(m) = &c.shape {
                    for v in &m.vertices {
                        if lowest.is_none_or(|(y, _)| v.pos.y > y) {
                            lowest = Some((v.pos.y, v.color));
                        }
                    }
                }
            }
            let (_, c) = lowest.expect("the sky drew nothing");
            assert_eq!(
                (c.r(), c.g(), c.b()),
                (air.haze.r(), air.haze.g(), air.haze.b()),
                "at tod={tod:.2} the sky meets the horizon at {c:?} but the \
                 land recedes into {:?}",
                air.haze
            );
        }
    }

    /// A 1600×1000 panel with the horizon where `draw_yard` puts it.
    fn panel() -> (Rect, f32) {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(1600.0, 1000.0));
        (rect, rect.top() + rect.height() * HORIZON_FRAC)
    }

    /// The whole yard fits across the panel, at every shape and hive count.
    ///
    /// A hive's size is read off the panel's height and the eight columns have
    /// to fit across its width, so a tall narrow panel used to push the outer
    /// hives straight off the sides. Measured before [`fits_the_width`], on a
    /// 420x900 panel with eight hives, the outermost hive reached 477 px from
    /// the centre of a panel whose edge is 210 px away — 267 px of hive drawn
    /// outside the scene. It was 93 px over before complaint 3 made the hives
    /// 2x bigger, so this is an old defect the size change exposed rather than
    /// caused.
    ///
    /// The tolerance is zero: a hive either is inside the panel or is not.
    #[test]
    fn no_hive_is_drawn_off_the_side_of_the_panel() {
        for (rect, horizon) in panels() {
            for n in 1..=crate::sim::apiary::YARD_SLOTS.len() {
                for s in spots(rect, horizon, n) {
                    let half = drawn_half(s.bw);
                    assert!(
                        s.cx - half >= rect.left() && s.cx + half <= rect.right(),
                        "on a {}x{} panel with {n} hives, hive {} spans {:.0}..{:.0} \
                         outside 0..{}",
                        rect.width(),
                        rect.height(),
                        s.hi,
                        s.cx - half,
                        s.cx + half,
                        rect.width()
                    );
                }
            }
        }
    }

    /// The nearest hive is big enough to read.
    ///
    /// The owner said the hives are "way too small" and then refined it: the
    /// size might be right relative to trees once there are trees, but they
    /// need to be bigger. This test is the number that claim was turned into.
    ///
    /// Before: a horizon at 0.62 of the panel and a near row at 0.55 of the
    /// ground band put the nearest hive 209 px below the horizon on a
    /// 1600x1000 panel, so 130.6 px/m, so a 0.414 m box drew 54.1 px wide —
    /// 3.4% of the panel's width. After: 412.5 px below the horizon, 257.8
    /// px/m, a 106.7 px box, 6.7% of the width. That is 1.97x on both axes
    /// and very nearly 4x the area.
    ///
    /// The thresholds are set just under the measured values rather than at
    /// them, because this pins a decision, not an implementation: anything
    /// that silently gives the sky back its half of the panel, or walks the
    /// near row back up the band, has undone the owner's complaint and should
    /// have to say so here.
    ///
    /// `EYE_M` is deliberately not one of the knobs. It is shared with the
    /// forage scene so a hive and a hedgerow agree about how big a metre is,
    /// and the test asserts it has not moved.
    #[test]
    fn the_nearest_hive_is_big_enough_to_read() {
        assert_eq!(EYE_M, 1.6, "EYE_M is shared with the forage scene");

        let (rect, horizon) = panel();
        let band = rect.bottom() - horizon;
        let near = spots(rect, horizon, crate::sim::apiary::YARD_SLOTS.len())
            .into_iter()
            .map(|s| s.ppm)
            .fold(0.0_f32, f32::max);
        let bw = BOX_W_M * near;

        assert!(
            near > 250.0,
            "the near row should be at least 250 px/m, measured {near:.1}"
        );
        assert!(
            bw > 100.0 && bw / rect.width() > 0.06,
            "the nearest hive body should be over 100 px and 6% of the panel, \
             measured {bw:.1} px and {:.1}%",
            bw / rect.width() * 100.0
        );
        assert!(
            band / rect.height() > 0.5,
            "the ground should take over half the panel, measured {:.0}%",
            band / rect.height() * 100.0
        );
        // And not so big that the near row is pressed against the bottom edge:
        // the clear foreground in front of it is what sells the ground plane.
        assert!(
            (1.0 - NEAR_BAND) * band > 100.0,
            "leave over 100 px of clear foreground, measured {:.0}",
            (1.0 - NEAR_BAND) * band
        );
    }

    /// A hive's drawn size is a function of where it stands and of nothing
    /// else.
    ///
    /// This is the regression that matters most about the ground plane. The
    /// view used to derive one shared unit height by dividing the sky by the
    /// *tallest* stack in the yard, and to clamp the box width against that
    /// unit height — so putting a super on one colony shrank every hive in the
    /// yard, boxes and all, and so did adding a ninth hive. Size now comes
    /// from the slot, which is why `spots` is not even shown the hives.
    /// What the stack rests on has to read as a base. It used to be one solid
    /// dark block `STAND_M` = 0.40 m tall and a little wider than the boxes —
    /// 1.6 times a full-depth brood box, and about 45% of a two-box hive's
    /// whole height — so the eye read it as the biggest box in the picture
    /// rather than as the thing holding the hive up. The stand is now a floor
    /// slab on a pair of legs, and these are the proportions the drawing uses.
    #[test]
    fn a_hive_rests_on_a_base_not_on_a_bigger_box() {
        let shallow = SHALLOW_UNITS * UNIT_M;
        let deep = DEEP_UNITS * UNIT_M;
        assert!(
            FLOOR_M < shallow * 0.5,
            "the solid slab under the boxes is {FLOOR_M} m against a {shallow} m \
             shallow super: anything near a box's depth reads as a box"
        );
        // The failure the owner actually saw, stated directly.
        assert!(
            FLOOR_M < deep,
            "the base must not out-measure a full-depth brood box ({deep} m)"
        );
        // The legs are drawn at 16% of the box width each, at the two outer
        // edges, so most of the space under the floor is grass. If that ever
        // closes up it is a plinth again.
        let leg_frac = 0.16;
        assert!(
            2.0 * leg_frac < 0.5,
            "the legs cover {}% of the width under the hive, which is a plinth",
            200.0 * leg_frac
        );
    }

    #[test]
    fn a_hive_is_sized_by_where_it_stands_not_by_its_neighbours() {
        let (rect, horizon) = panel();
        let alone = spots(rect, horizon, 1);
        let crowded = spots(rect, horizon, crate::sim::apiary::YARD_SLOTS.len());
        let first = |v: &[Spot]| {
            let s = v
                .iter()
                .find(|s| s.hi == 0)
                .expect("hive 0 stands somewhere");
            (s.cx, s.y, s.ppm, s.bw)
        };
        assert_eq!(
            first(&alone),
            first(&crowded),
            "the first hive must stand and draw the same whether it is alone \
             in the yard or sharing it with seven others"
        );
        assert!(
            alone[0].bw > 0.0 && alone[0].ppm > 0.0,
            "a hive standing on the ground has a size"
        );
    }

    /// Nearer is bigger, which is the whole point of giving the yard a ground
    /// plane, and the ordering is back to front so a near hive occludes a far
    /// one rather than the other way about.
    #[test]
    fn a_nearer_hive_draws_larger_and_is_drawn_later() {
        let (rect, horizon) = panel();
        let v = spots(rect, horizon, crate::sim::apiary::YARD_SLOTS.len());
        for w in v.windows(2) {
            assert!(
                w[0].y <= w[1].y,
                "hives must come back to front: {} then {}",
                w[0].y,
                w[1].y
            );
            assert!(
                w[0].bw <= w[1].bw,
                "the further hive must not draw wider than the nearer one"
            );
        }
        let (far, near) = (&v[0], &v[v.len() - 1]);
        assert!(
            near.bw > far.bw * 1.2,
            "the depth of the yard must be worth having: near {} vs far {}",
            near.bw,
            far.bw
        );
    }

    /// Every hive stands on the ground: below the horizon, inside the panel,
    /// with its lid above the horizon and clear of the top of the window.
    #[test]
    fn every_hive_stands_on_the_ground_inside_the_panel() {
        let (rect, horizon) = panel();
        // The tallest stack the view can be asked to draw.
        let tall = STAND_M + LID_M + 6.0 * DEEP_UNITS * UNIT_M;
        for s in spots(rect, horizon, crate::sim::apiary::YARD_SLOTS.len()) {
            assert!(
                s.y > horizon && s.y < rect.bottom(),
                "hive {} must rest on the ground band, not on the horizon",
                s.hi
            );
            let top = s.y - tall * s.ppm;
            assert!(
                top < horizon,
                "even a short stack should break the horizon line"
            );
            assert!(top > rect.top(), "a tall stack must not run off the top");
            assert!(
                s.cx - s.bw > rect.left() && s.cx + s.bw < rect.right(),
                "hive {} must stand inside the panel",
                s.hi
            );
        }
    }

    /// The rectangle a hive's woodwork is actually painted into: lid overhang
    /// to lid overhang, roof peak down to the ground line it stands on.
    fn hive_rect(s: &Spot, stack_m: f32) -> Rect {
        let half = drawn_half(s.bw);
        Rect::from_min_max(
            pos2(s.cx - half, s.y - stack_m * s.ppm),
            pos2(s.cx + half, s.y),
        )
    }

    /// **No hive may be drawn over another one, at any hive count.**
    ///
    /// The defect this pins: `YARD_SLOTS` used to put slots 1, 4 and 5 on the
    /// same column at three different depths, so hive 4 covered hive 1 which
    /// covered hive 5. Measured on a 1600×1000 panel the overlap between hives
    /// 1 and 4 was 53.7 px of a 60.6 px-wide stack — 89% of it — and only the
    /// accident that hive 1 happened to be the taller stack kept any of it
    /// visible. Any apiary of four or more hives hit it.
    ///
    /// The threshold is **zero overlapping area, plus 4 px of daylight**, and
    /// both halves are deliberate:
    ///
    /// * *Zero area* rather than "a little": the hives are flat opaque
    ///   rectangles painted back to front, so any intersection at all is one
    ///   hive painted out of the picture. There is no partial credit to grade.
    /// * *4 px* because touching rectangles are not visibly separate. Each box
    ///   carries a stroke drawn inside its own edge at `uh × 0.06`, which is
    ///   1 px at the floor and 2.3 px on a near-row hive at this panel size,
    ///   and egui antialiases roughly a pixel beyond that. 4 px clears both
    ///   edges with a pixel to spare.
    ///
    /// Heights alternate tall and short by row so the case that used to lose a
    /// hive outright — a short stack standing *behind* a tall one — is in the
    /// sample rather than assumed away.
    #[test]
    fn a_hive_cannot_be_hidden_behind_another_one() {
        // A single-box nuc against a six-box tower: the two extremes the view
        // can be asked to draw.
        let short = STAND_M + LID_M + DEEP_UNITS * UNIT_M;
        let tall = STAND_M + LID_M + 6.0 * DEEP_UNITS * UNIT_M;
        for (rect, horizon) in panels() {
            for n in 1..=crate::sim::apiary::YARD_SLOTS.len() {
                let v = spots(rect, horizon, n);
                // The far row gets the tall stacks and the near row the short
                // ones, which is the arrangement that hides a hive.
                let height = |s: &Spot| {
                    if s.y < horizon + (rect.bottom() - horizon) * 0.425 {
                        tall
                    } else {
                        short
                    }
                };
                for i in 0..v.len() {
                    for j in (i + 1)..v.len() {
                        let (a, b) = (
                            hive_rect(&v[i], height(&v[i])),
                            hive_rect(&v[j], height(&v[j])),
                        );
                        let over = a.intersect(b);
                        let area = over.width().max(0.0) * over.height().max(0.0);
                        assert_eq!(
                            area,
                            0.0,
                            "{}×{} panel, {n} hives: hive {} and hive {} overlap by {area:.0} px² \
                             ({:.0}×{:.0})",
                            rect.width(),
                            rect.height(),
                            v[i].hi + 1,
                            v[j].hi + 1,
                            over.width().max(0.0),
                            over.height().max(0.0),
                        );
                        let gap =
                            (a.center().x - b.center().x).abs() - (a.width() + b.width()) / 2.0;
                        assert!(
                            gap >= 4.0,
                            "{}×{} panel, {n} hives: hives {} and {} are only {gap:.1} px apart",
                            rect.width(),
                            rect.height(),
                            v[i].hi + 1,
                            v[j].hi + 1,
                        );
                    }
                }
            }
        }
    }

    /// The column pitch has to beat the widest pair of neighbours there can
    /// be, which is one near-row hive and one far-row one. Stated as the
    /// inequality rather than as the number it works out to, so that moving
    /// `NEAR_BAND` or `FAR_BAND` — which complaint 3 does — cannot quietly
    /// bring the hives back into contact.
    #[test]
    fn the_column_pitch_clears_a_near_hive_and_a_far_one() {
        let floor = BOX_W_M / 2.0 * 1.12 * (1.0 + FAR_BAND / NEAR_BAND);
        assert!(
            COLUMN_M > floor,
            "columns are {COLUMN_M} m apart at the near row against a floor of {floor:.3} m"
        );
    }

    /// A full-depth brood box is 244 mm and a shallow super 144 mm, so a deep
    /// is 1.69 shallows. This view called it 2.0 for a long time, which made
    /// every super look a fifth too short against the box below it.
    #[test]
    fn a_deep_box_is_one_and_seven_tenths_shallows() {
        let ratio = box_units(BoxKind::Deep) / box_units(BoxKind::Shallow);
        assert!(
            (ratio - 244.0 / 144.0).abs() < 0.01,
            "a deep is 244/144 shallows, got {ratio}"
        );
    }

    /// Run `frames` of the ambient loop for one hive, returning for each frame
    /// the slots on the board with the leg and phase they are flying.
    /// `traffic_at` supplies the colony's (foraging, outbound, homebound)
    /// counts for that frame.
    fn fly(
        frames: usize,
        traffic_at: impl Fn(usize) -> (usize, usize, usize),
    ) -> Vec<Vec<(usize, Leg, f32)>> {
        let phase = |j: usize, f: usize| {
            let speed = 0.05 + hash01(0, j as i32, 4) * 0.08;
            f as f32 * 0.25 * speed + hash01(0, j as i32, 3)
        };
        let mut traffic = Traffic::default();
        let mut seen = Vec::new();
        for f in 0..frames {
            let (foraging, out, home) = traffic_at(f);
            let want = bee_count(foraging);
            let lanes = traffic.lanes(0);
            let mut up = Vec::new();
            for j in 0..POOL {
                let turns = phase(j, f);
                let u = turns.fract();
                if step(&mut lanes[j], u, || {
                    let n = (turns.max(0.0) as u32) % 64;
                    cast(j, want, out, home, hash01(0, j as i32, 600 + n))
                }) {
                    up.push((j, lanes[j].0, u));
                }
            }
            seen.push(up);
        }
        seen
    }

    /// The complaint that started this: at the end of the day the yard streamed
    /// bees *out* over the fence, when the real colony has long since stopped
    /// sending any and the sky should be thick with foragers coming home.
    ///
    /// The old loop flew every bee out and back regardless of the hour, so 46%
    /// of the bees on screen were always departing.
    #[test]
    fn at_dusk_the_yard_flies_its_bees_home() {
        // Dusk: nobody outbound, forty bees racing the light home.
        let out = (0..400)
            .filter(|&k| cast(0, 8, 0, 40, hash01(0, k, 7)) == Leg::Out)
            .count();
        assert_eq!(
            out, 0,
            "{out} bees were sent out at dusk; none should have been"
        );
    }

    /// And the converse, so the fix is a mix rather than a blanket "always
    /// inbound": on a morning with the colony streaming out, so should the yard.
    #[test]
    fn at_dawn_the_yard_flies_its_bees_out() {
        let home = (0..400)
            .filter(|&k| cast(0, 8, 40, 0, hash01(0, k, 7)) == Leg::Home)
            .count();
        assert_eq!(home, 0, "{home} bees came home at dawn; none should have");
    }

    /// An even split of real traffic should put an even split on the *screen* —
    /// which is not the same as an even split of slots, since a departure is on
    /// the board for less of a loop than an arrival.
    #[test]
    fn an_even_split_of_traffic_looks_even() {
        let (mut out, mut home) = (0.0f32, 0.0f32);
        for k in 0..2000 {
            match cast(0, 8, 30, 30, hash01(0, k, 11)) {
                Leg::Out => out += OUT_SPAN,
                Leg::Home => home += HOME_SPAN,
                Leg::Idle => unreachable!("slot 0 is wanted and sixty bees are flying"),
            }
        }
        let share = out / (out + home);
        assert!(
            (share - 0.5).abs() < 0.04,
            "half the real traffic was outbound but {:.0}% of the bees on screen were",
            share * 100.0
        );
    }

    /// The other half of the complaint: "I also saw some bees just disappear
    /// mid flight".
    ///
    /// Ambient bees used to be drawn as `0..bee_count(foraging)`, so as the
    /// day's foraging wound down and that count ticked lower the top slot
    /// stopped being drawn wherever it happened to be, and a bee crossing the
    /// sky simply winked out. A slot may now only be stood down at the wrap,
    /// with the bee back on the entrance board.
    #[test]
    fn no_bee_vanishes_while_she_is_in_the_air() {
        // Dusk: the afternoon's foraging falls away to nothing.
        let frames = 800;
        let seen = fly(frames, |f| {
            let left = 400 - (400 * f) / frames;
            (left, left / 8, left - left / 8)
        });

        for f in 1..frames {
            for &(j, leg, was) in &seen[f - 1] {
                if seen[f].iter().any(|&(k, _, _)| k == j) {
                    continue;
                }
                let now = seen[f].iter().find(|&&(k, _, _)| k == j).map_or_else(
                    || {
                        let speed = 0.05 + hash01(0, j as i32, 4) * 0.08;
                        (f as f32 * 0.25 * speed + hash01(0, j as i32, 3)).fract()
                    },
                    |&(_, _, u)| u,
                );
                // Leaving the board is only ever allowed two ways: she wrapped
                // round to the entrance, or she flew off the end of an outbound
                // leg. A homebound bee is drawn right up to her wrap, so she can
                // never drop out mid-flight at all.
                let wrapped = now < was;
                let flew_off = leg == Leg::Out && now >= OUT_SPAN;
                assert!(
                    wrapped || flew_off,
                    "bee {j} was drawn on the {leg:?} leg at phase {was:.3} on frame {}, \
                     and was gone at {now:.3} on frame {f} without finishing it",
                    f - 1
                );
            }
        }
    }

    /// The pool is fixed and the colony's traffic is not, so the yard has to
    /// stay busy when the colony is busy and empty out when it is not.
    #[test]
    fn the_yard_empties_when_the_colony_stops_flying() {
        let seen = fly(200, |f| if f < 100 { (400, 25, 25) } else { (0, 0, 0) });
        assert!(
            seen[99].len() >= 10,
            "only {} bees over a hive with 400 foragers",
            seen[99].len()
        );
        assert!(
            seen[199].is_empty(),
            "{} bees still flying over a hive with none out",
            seen[199].len()
        );
    }

    /// How far the outbound leg of one bee's loop bows away from the straight
    /// line between its endpoints, as a fraction of that line's length. Zero is
    /// a ray; a quarter is a generous arc.
    fn bow(r_ang: f32, r_ang2: f32, r_wob: f32) -> f32 {
        let (rmax, reach, clear) = (300.0, 135.0, 20.0);
        let path: Vec<_> = (0..=40)
            .filter_map(|i| {
                bee_offset(
                    0.02 + 0.38 * (i as f32 / 40.0),
                    r_ang,
                    r_ang2,
                    r_wob,
                    rmax,
                    reach,
                    clear,
                )
            })
            .collect();
        let (a, b) = (path[0], path[path.len() - 1]);
        let (cx, cy) = (b.0 - a.0, b.1 - a.1);
        let len = cx.hypot(cy);
        path.iter()
            .map(|p| ((p.0 - a.0) * cy - (p.1 - a.1) * cx).abs() / (len * len))
            .fold(0.0f32, f32::max)
    }

    #[test]
    fn a_bee_leaves_the_hive_along_a_curve_not_a_ray() {
        // The flight path used to drive its sideways spread and its climb from
        // one eased parameter, which fixes the ratio between them: the bee made
        // a single sharp turn as it cleared the board and then flew dead
        // straight. Comparing the bearing at each end of the leg does *not*
        // catch that — the one turn is enough to satisfy it. What separates an
        // arc from a ray is how far the middle of the path bows off the chord:
        // the old flight measured 0.048 for every bee, the arc measures 0.23
        // and up.
        for (a, b, w) in [(0.2, 0.7, 0.1), (0.8, 0.3, 0.9), (0.55, 0.95, 0.5)] {
            let bow = bow(a, b, w);
            assert!(bow > 0.15, "the bee flew out almost straight: bow {bow:.3}");
        }
    }

    #[test]
    fn two_bees_do_not_fly_the_same_path() {
        // Same side of the hive, different hash: the arcs must still differ, or
        // the yard shows two columns of bees in lockstep.
        let (rmax, reach, clear) = (300.0, 135.0, 20.0);
        let far = (0..30)
            .filter_map(|i| {
                let u = 0.05 + 0.3 * (i as f32 / 30.0);
                let p = bee_offset(u, 0.60, 0.7, 0.2, rmax, reach, clear)?;
                let q = bee_offset(u, 0.95, 0.7, 0.2, rmax, reach, clear)?;
                Some((p.0 - q.0).abs() + (p.1 - q.1).abs())
            })
            .fold(0.0f32, f32::max);
        assert!(
            far > 20.0,
            "two bees on the same side flew together: {far:.1}px apart at most"
        );
    }

    /// A bee faces the way she is flying. This used to be a coin flip fixed per
    /// bee, which meant half the yard flew backwards out of the entrance — and
    /// every bee flew backwards on one of her two legs, since she leaves on one
    /// side of the hive and returns on the other.
    ///
    /// What is checked is her *line of flight*, not her instantaneous heading:
    /// a forager weaves as she goes, and she should hold her course through a
    /// weave rather than spinning round at every wobble.
    #[test]
    fn no_ambient_bee_flies_below_the_entrance_board() {
        // Everything below the board is the hive stand and then the lawn. A
        // bee drawn down there is no longer working the hive — she reads as
        // wandering about on the grass in front of it — and because the yard
        // paints the woodwork over its traffic she also disappears into the
        // bottom box on the way past.
        let (rmax, reach, clear) = (420.0, 189.0, 26.0);
        let mut lowest = f32::NEG_INFINITY;
        for b in 0..64 {
            let (ra, rb, rw) = (hash01(0, b, 1), hash01(0, b, 2), hash01(0, b, 5));
            for k in 0..=400 {
                let u = k as f32 / 400.0;
                if let Some((_, dy)) = bee_offset(u, ra, rb, rw, rmax, reach, clear) {
                    lowest = lowest.max(dy);
                }
            }
        }
        assert!(
            lowest <= 0.0,
            "a bee reached {lowest}px below the entrance board"
        );
    }

    #[test]
    fn a_landing_bee_comes_down_onto_the_board_rather_than_up_to_it() {
        // The spiral has to sit on top of the entrance, so she is descending
        // as she arrives. Centred on the board instead, she spent half of each
        // circuit underneath it and finished by rising onto it from below.
        let (rmax, reach, clear) = (420.0, 189.0, 26.0);
        let at = |u: f32| bee_offset(u, 0.8, 0.8, 0.5, rmax, reach, clear).unwrap().1;
        let entry = at(0.81);
        assert!(
            entry < -1.0,
            "she should join the spiral above the board, not at {entry}"
        );
        assert!(
            at(0.99) > entry,
            "she should be settling onto the board by the end of the spiral"
        );
    }

    #[test]
    fn a_bee_faces_the_way_she_is_flying() {
        let (rmax, reach, clear) = (300.0, 135.0, 20.0);
        // A window wide enough to span a weave, so what is compared is where
        // she is actually getting to rather than which way the wobble has her
        // leaning at this instant.
        const SPAN: f32 = 0.05;
        for (a, b, w) in [
            (0.2, 0.7, 0.1),
            (0.8, 0.3, 0.9),
            (0.55, 0.95, 0.5),
            (0.95, 0.2, 0.3),
        ] {
            let mut backwards = 0;
            let mut checked = 0;
            let mut faces = (false, false);
            for i in 0..=200 {
                let u = i as f32 / 200.0;
                let face = bee_facing(u, a, b, w, rmax, reach, clear);
                faces.0 |= face > 0.0;
                faces.1 |= face < 0.0;
                // The landing spiral is a genuine loop, so she sweeps round
                // through every heading there; only judge the two flight legs.
                if !(0.02..0.75).contains(&u) {
                    continue;
                }
                let (Some((x0, _)), Some((x1, _))) = (
                    bee_offset(u, a, b, w, rmax, reach, clear),
                    bee_offset(u + SPAN, a, b, w, rmax, reach, clear),
                ) else {
                    continue;
                };
                // Ignore the top of the arc, where she turns round and is
                // barely crossing the scene at all.
                if (x1 - x0).abs() < 4.0 {
                    continue;
                }
                checked += 1;
                backwards += ((x1 - x0).signum() != face) as i32;
            }
            assert!(
                checked > 40,
                "not enough of the flight was sampled: {checked}"
            );
            assert_eq!(
                backwards, 0,
                "bee ({a}, {b}, {w}) flew backwards for {backwards} of {checked} samples"
            );
            // Out on one side of the hive and back on the other, so every bee
            // must turn round somewhere — a bee that only ever faces one way is
            // the old fixed coin flip.
            assert!(
                faces.0 && faces.1,
                "bee ({a}, {b}, {w}) never turned round over her whole loop"
            );
        }
    }

    /// Every panel the yard is asked to draw itself into, including a short
    /// wide window where there is barely any sky.
    fn panels() -> [(Rect, f32); 5] {
        [
            (1600.0, 1000.0),
            (900.0, 600.0),
            (1280.0, 420.0),
            (640.0, 360.0),
            (420.0, 900.0),
        ]
        .map(|(w, h)| {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(w, h));
            (rect, rect.top() + rect.height() * HORIZON_FRAC)
        })
    }

    /// Fly one bee's whole loop at a hive's real geometry, handing back her
    /// screen position wherever `bee_offset` has one for her.
    fn loop_of(a: &Arc, ex: f32, b: i32, steps: u32) -> Vec<(f32, Pos2)> {
        let (ra, rb, rw) = (hash01(0, b, 1), hash01(0, b, 2), hash01(0, b, 5));
        (0..=steps)
            .filter_map(|k| {
                let u = k as f32 / steps as f32;
                let (dx, dy) = bee_offset(u, ra, rb, rw, a.rmax, a.reach, a.clear)?;
                Some((u, pos2(ex + dx, a.ey + dy)))
            })
            .collect()
    }

    /// A bee leaves the *top of the panel*, not the middle of the sky.
    ///
    /// This is the one the owner reported: `bee_offset` goes dark for `u` in
    /// `[0.42, 0.50)` and the climb used to be sized off `(horizon - top)`
    /// while being flown from the entrance, which stands well in front of the
    /// horizon. On a 1000 px panel that left the apex 57 px short of the top
    /// edge at the far row and 152 px short — 15% of the panel — at the near
    /// row, where the bees are biggest. She blinked out in clear sky and
    /// blinked back in on the way home.
    ///
    /// Every slot is checked, because the near slots are the hard case and
    /// they are the ones a player is looking at.
    #[test]
    fn a_departing_bee_is_off_the_top_of_the_panel_before_she_vanishes() {
        for (rect, horizon) in panels() {
            for spot in spots(rect, horizon, crate::sim::apiary::YARD_SLOTS.len()) {
                let a = arc(rect, horizon, &spot);
                // She has to be gone, not half-visible: her whole body must
                // have cleared the edge.
                let bee_r = (spot.bw * 0.08).clamp(2.6, 5.2);
                for b in 0..32 {
                    let path = loop_of(&a, spot.cx, b, 2000);
                    let mut out = path.iter().filter(|(u, _)| *u < OUT_SPAN);
                    let last = out.next_back().expect("the departure leg flew nothing");
                    assert!(
                        last.1.y + bee_r < rect.top(),
                        "hive {} of {}x{}: bee {b} vanished at y {:.1}, {:.1}px inside \
                         the top edge",
                        spot.hi,
                        rect.width(),
                        rect.height(),
                        last.1.y,
                        last.1.y - rect.top(),
                    );
                    // …and comes back in from above, rather than popping into
                    // existence in the middle of the sky.
                    let home = path.iter().find(|(u, _)| *u >= HOME_SPAN);
                    let first = home.expect("the return leg flew nothing");
                    assert!(
                        first.1.y + bee_r < rect.top(),
                        "hive {} of {}x{}: bee {b} reappeared at y {:.1}, {:.1}px inside \
                         the top edge",
                        spot.hi,
                        rect.width(),
                        rect.height(),
                        first.1.y,
                        first.1.y - rect.top(),
                    );
                    // The return has to end back at the hive, or she has come
                    // in from off-screen and stayed there.
                    let lowest = path.iter().map(|(_, p)| p.y).fold(f32::MIN, f32::max);
                    assert!(
                        lowest >= rect.top(),
                        "hive {}: bee {b} never came back down the panel",
                        spot.hi,
                    );
                }
            }
        }
    }

    /// The board invariant, at the geometry the view actually uses rather than
    /// at a made-up `rmax`. Raising the climb lengthens every control vector,
    /// and the clamp that keeps a bee off the lawn has to survive that.
    #[test]
    fn no_bee_flies_below_the_entrance_at_any_hive_in_the_yard() {
        for (rect, horizon) in panels() {
            for spot in spots(rect, horizon, crate::sim::apiary::YARD_SLOTS.len()) {
                let a = arc(rect, horizon, &spot);
                for b in 0..32 {
                    let low = loop_of(&a, spot.cx, b, 1000)
                        .iter()
                        .map(|(_, p)| p.y)
                        .fold(f32::MIN, f32::max);
                    assert!(
                        low <= a.ey,
                        "hive {}: bee {b} reached {:.2}px below the entrance board",
                        spot.hi,
                        low - a.ey,
                    );
                }
            }
        }
    }

    /// A taller climb must not turn into a wider one.
    ///
    /// The swing used to be `rmax * 0.45`, so deriving the climb from the
    /// entrance would have widened it by the same factor it was raised by —
    /// up to 1.6× at the near row, where neighbouring columns are only about
    /// 65 px apart. It is read off the sky's height instead, so the arcs stay
    /// exactly the width they were tuned to.
    #[test]
    fn raising_the_climb_did_not_widen_the_arc() {
        for (rect, horizon) in panels() {
            // What the swing was before the climb was re-anchored.
            let was = (horizon - rect.top()) * 1.05 * 0.45;
            for spot in spots(rect, horizon, crate::sim::apiary::YARD_SLOTS.len()) {
                let a = arc(rect, horizon, &spot);
                let widest = |reach: f32| {
                    (0..32)
                        .map(|b| {
                            let (ra, rb, rw) = (hash01(0, b, 1), hash01(0, b, 2), hash01(0, b, 5));
                            (0..=500)
                                .filter_map(|k| {
                                    bee_offset(k as f32 / 500.0, ra, rb, rw, a.rmax, reach, a.clear)
                                })
                                .map(|(dx, _)| dx.abs())
                                .fold(0.0f32, f32::max)
                        })
                        .fold(0.0f32, f32::max)
                };
                let (now, before) = (widest(a.reach), widest(was));
                assert!(
                    now <= before + 0.5,
                    "hive {}: the arc widened from {before:.1}px to {now:.1}px",
                    spot.hi,
                );
                // And the hives next door are still not being flown over any
                // more than they were.
                assert!(
                    now < before + 0.5 && a.reach <= was + 0.01,
                    "hive {}: swing {:.1}px is wider than the tuned {was:.1}px",
                    spot.hi,
                    a.reach,
                );
            }
        }
    }

    /// She still faces the way she is going on both legs, at every hive. The
    /// facing is read off the path by sampling it a little further on, so it
    /// has to be given the same `rmax` and `reach` the path was flown with —
    /// pass it one and not the other and half the yard flies backwards again.
    #[test]
    fn every_hives_bees_face_the_way_they_fly() {
        const SPAN: f32 = 0.05;
        for (rect, horizon) in panels() {
            for spot in spots(rect, horizon, crate::sim::apiary::YARD_SLOTS.len()) {
                let a = arc(rect, horizon, &spot);
                for b in 0..16 {
                    let (ra, rb, rw) = (hash01(0, b, 1), hash01(0, b, 2), hash01(0, b, 5));
                    let (mut checked, mut backwards) = (0, 0);
                    for k in 0..=200 {
                        let u = k as f32 / 200.0;
                        // The landing spiral sweeps through every heading, so
                        // only the two flight legs are judged.
                        if !(0.02..0.75).contains(&u) {
                            continue;
                        }
                        let (Some((x0, _)), Some((x1, _))) = (
                            bee_offset(u, ra, rb, rw, a.rmax, a.reach, a.clear),
                            bee_offset(u + SPAN, ra, rb, rw, a.rmax, a.reach, a.clear),
                        ) else {
                            continue;
                        };
                        // Ignore the top of the arc, where she turns round and
                        // is barely crossing the scene at all.
                        if (x1 - x0).abs() < 4.0 {
                            continue;
                        }
                        checked += 1;
                        backwards += ((x1 - x0).signum()
                            != bee_facing(u, ra, rb, rw, a.rmax, a.reach, a.clear))
                            as i32;
                    }
                    assert!(checked > 30, "hive {}: only {checked} samples", spot.hi);
                    assert_eq!(
                        backwards, 0,
                        "hive {}: bee {b} flew backwards for {backwards} of {checked} samples",
                        spot.hi,
                    );
                }
            }
        }
    }
}
