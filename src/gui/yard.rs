//! The apiary yard: a zoomed-in illustration of the selected apiary's hives
//! standing in a row on the grass, each drawn as a little stack of wooden
//! boxes, with ambient foragers streaming out of the entrance and drifting back
//! in. It mirrors the terminal [`crate::ui::apiary`] view — the motion is purely
//! decorative (it does not map real bee positions); the busier a hive really is
//! foraging, the more bees you see buzzing around it.

use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, pos2, vec2};

use crate::App;
use crate::geometry::hash01;
use crate::sim::interior::{BoxKind, Material};

use super::overlay;
use super::palette::lerp;

/// Base sky/ground/night colours; everything is dimmed toward `NIGHT` by the
/// current daylight so the yard darkens with the overworld.
const SKY_TOP: Color32 = Color32::from_rgb(96, 150, 206);
const SKY_HORIZON: Color32 = Color32::from_rgb(158, 198, 226);
const GROUND: Color32 = Color32::from_rgb(74, 108, 54);
const GROUND_DK: Color32 = Color32::from_rgb(58, 90, 44);
const NIGHT: Color32 = Color32::from_rgb(14, 17, 30);

/// Stack proportions, in "box units" (a deep box is two units tall, a shallow
/// super one); the shared unit pixel height is chosen so the tallest hive fills
/// most of the sky and shorter ones stand proportionally lower.
const DEEP_UNITS: f32 = 2.0;
const SHALLOW_UNITS: f32 = 1.0;
const BASE_UNITS: f32 = 0.7;
const LID_UNITS: f32 = 0.7;

/// Dim `c` toward night by the current daylight `light` (0 = midnight … 1 =
/// full day), matching the overworld's day/night feel.
fn dim(c: Color32, light: f32) -> Color32 {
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
        Material::Pine => (Color32::from_rgb(150, 110, 66), Color32::from_rgb(96, 68, 38)),
        Material::Cedar => (Color32::from_rgb(160, 84, 52), Color32::from_rgb(104, 50, 30)),
        Material::Poly => (Color32::from_rgb(224, 226, 218), Color32::from_rgb(180, 182, 174)),
    }
}

/// The apiary yard scene for the selected apiary. Returns the index of a hive
/// the player clicked, if any (so the caller can open its comb). `sub_tick` is
/// unused for now (the ambient motion is driven by wall-clock time) but kept for
/// signature parity with the other views.
pub fn draw_yard(ui: &mut egui::Ui, app: &App, _sub_tick: f32) -> Option<usize> {
    let time = ui.input(|i| i.time) as f32;
    let avail = ui.available_size();
    let (resp, painter) = ui.allocate_painter(avail, Sense::click());
    let rect = painter.clip_rect();
    let light = app.clock.light();

    let horizon = rect.top() + rect.height() * 0.62;
    draw_sky(&painter, rect, horizon, light);
    draw_ground(&painter, rect, horizon, light);

    let apiary = &app.apiaries[app.sel_apiary.min(app.apiaries.len().saturating_sub(1))];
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

    // A shared unit height so the tallest hive fills ~85% of the sky.
    let max_units = apiary
        .hives
        .iter()
        .map(|h| BASE_UNITS + LID_UNITS + (0..h.boxes()).map(|bi| box_units(h.box_kind(bi))).sum::<f32>())
        .fold(1.0f32, f32::max);
    let sky_h = (horizon - rect.top() - 24.0).max(24.0);
    let uh = (sky_h * 0.85 / max_units).clamp(6.0, 40.0);

    let slot_w = rect.width() / n as f32;
    let bw = (slot_w * 0.5).clamp(14.0, uh * 3.4);

    // Ambient bees are drawn first so the hives sit in front of them.
    for (hi, hive) in apiary.hives.iter().enumerate() {
        let cx = rect.left() + (hi as f32 + 0.5) * slot_w;
        let stack_top_gap = BASE_UNITS * uh; // entrance sits on the bottom box
        let ex = cx;
        let ey = horizon - stack_top_gap - 2.0;
        let rmax = (horizon - rect.top()) * 1.05;
        let clear = bw / 2.0 + 6.0;
        let shown = bee_count(hive.bees_foraging());
        for j in 0..shown {
            let ha = |k: u32| hash01(hi as i32, j as i32, k);
            let speed = 0.05 + ha(4) * 0.08;
            let u = (time * speed + ha(3)).fract();
            let Some((dx, dy)) = bee_offset(u, ha(1), ha(2), ha(5), rmax, clear) else {
                continue;
            };
            draw_bee(&painter, pos2(ex + dx, ey + dy), time, (hi * 97 + j) as u64, light);
        }
    }

    // Hives (front) + number labels.
    for (hi, hive) in apiary.hives.iter().enumerate() {
        let cx = rect.left() + (hi as f32 + 0.5) * slot_w;
        draw_hive_stack(&painter, cx, horizon, bw, uh, hive, light);

        let selected = hi == app.sel_hive;
        let label = format!("{}", hi + 1);
        let ly = horizon + 14.0;
        let anchor = pos2(cx, ly);
        if selected {
            let galley = painter.layout_no_wrap(
                label.clone(),
                FontId::proportional(15.0),
                Color32::BLACK,
            );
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

    // The yard's own local weather, drawn over the scene like the terminal
    // apiary view does, but under the title so the caption stays legible.
    overlay::precip(&painter, rect, app.weather().sky, time as f64);

    title(&painter, rect, app, apiary_name(app));

    // A click on the yard opens the hive whose vertical slot it fell in.
    if resp.clicked() && let Some(p) = resp.interact_pointer_pos() {
        let hi = ((p.x - rect.left()) / slot_w).floor() as i32;
        if hi >= 0 && (hi as usize) < n {
            return Some(hi as usize);
        }
    }
    None
}

fn apiary_name(app: &App) -> String {
    let ap = &app.apiaries[app.sel_apiary.min(app.apiaries.len().saturating_sub(1))];
    let bees: usize = ap.hives.iter().map(|h| h.population()).sum();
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
    uh: f32,
    hive: &crate::sim::hive::Hive,
    light: f32,
) {
    let half = bw / 2.0;
    // Stand: a slightly wider dark plinth the stack rests on.
    let base_h = BASE_UNITS * uh;
    let stand = Rect::from_min_max(
        pos2(cx - half - 2.0, baseline - base_h),
        pos2(cx + half + 2.0, baseline),
    );
    painter.rect_filled(stand, 1.0, dim(Color32::from_rgb(60, 44, 26), light));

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
            Stroke::new((uh * 0.08).max(1.0), dim(Color32::from_rgb(50, 35, 20), light)),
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
    let lid_h = LID_UNITS * uh;
    let over = half + (bw * 0.12).max(3.0);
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

/// A little two-tone bee dot with a flickering wing.
fn draw_bee(painter: &Painter, p: Pos2, time: f32, seed: u64, light: f32) {
    let body = dim(Color32::from_rgb(30, 22, 10), light);
    let stripe = dim(Color32::from_rgb(250, 210, 70), light);
    let wing = Color32::from_rgba_unmultiplied(230, 240, 255, 130);
    let ph = (seed & 0xff) as f32;
    let flick = ((time * 20.0 + ph).sin() * 1.2).abs() + 1.0;
    painter.circle_filled(pos2(p.x, p.y - 1.6), flick, wing);
    painter.circle_filled(p, 2.2, body);
    painter.circle_filled(p, 1.3, stripe);
}

fn draw_sky(painter: &Painter, rect: Rect, horizon: f32, light: f32) {
    let bands = 40;
    let top = rect.top();
    for i in 0..bands {
        let f0 = i as f32 / bands as f32;
        let f1 = (i + 1) as f32 / bands as f32;
        let y0 = top + (horizon - top) * f0;
        let y1 = top + (horizon - top) * f1;
        let col = dim(lerp(SKY_TOP, SKY_HORIZON, f0), light);
        painter.rect_filled(
            Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.right(), y1)),
            0.0,
            col,
        );
    }
}

fn draw_ground(painter: &Painter, rect: Rect, horizon: f32, light: f32) {
    painter.rect_filled(
        Rect::from_min_max(pos2(rect.left(), horizon), rect.right_bottom()),
        0.0,
        dim(GROUND, light),
    );
    // A scatter of darker tufts so the grass isn't a flat slab.
    let rows = ((rect.bottom() - horizon) / 12.0) as i32;
    for gy in 0..rows {
        let y = horizon + gy as f32 * 12.0 + 6.0;
        let cols = (rect.width() / 12.0) as i32;
        for gx in 0..cols {
            if hash01(gx, gy, 7) < 0.14 {
                let x = rect.left() + gx as f32 * 12.0 + 6.0;
                painter.circle_filled(pos2(x, y), 2.0, dim(GROUND_DK, light));
            }
        }
    }
}

/// How many ambient bees to buzz around a hive foraging `foraging` real bees; a
/// gentle square-root curve keeps a busy hive looking busier without clutter.
fn bee_count(foraging: usize) -> usize {
    if foraging == 0 {
        return 0;
    }
    ((foraging as f32).sqrt() * 1.2).round().clamp(1.0, 28.0) as usize
}

/// The screen-space offset (in pixels) of an ambient bee from its hive entrance
/// at loop phase `u` in `0..1`, ported from the terminal yard view. Returns
/// `None` while the bee is off past the top of the scene (the pause between
/// leaving and returning). Bees skim sideways out of the entrance before
/// climbing, fan out with a wandering wiggle, and spiral back in to land.
fn bee_offset(
    u: f32,
    r_ang: f32,
    r_ang2: f32,
    r_wob: f32,
    rmax: f32,
    clear: f32,
) -> Option<(f32, f32)> {
    let ss = |x: f32| x * x * (3.0 - 2.0 * x);
    let side_out = if r_ang < 0.5 { -1.0 } else { 1.0 };
    let side_in = if r_ang2 < 0.5 { -1.0 } else { 1.0 };
    let reach_x = rmax * 0.45;
    let wob = 3.0 + r_wob * 6.0;
    let wobn = 2.0 + (r_wob * 3.0).floor();
    let phase = r_ang * TAU;

    if u < 0.42 {
        let d = u / 0.42;
        let skim = ss((d / 0.30).min(1.0));
        let climb = ss(((d - 0.20) / 0.80).max(0.0));
        let wiggle = climb * ((d * wobn * TAU + phase).sin()) * wob;
        let dx = side_out * (clear * skim + reach_x * climb) + wiggle;
        let dy = -rmax * climb + skim * (1.0 - skim) * 3.0;
        Some((dx, dy))
    } else if u < 0.50 {
        None
    } else if u < 0.80 {
        let d = (u - 0.50) / 0.30;
        let fall = ss(d);
        let wiggle = (1.0 - fall) * ((d * wobn * TAU + phase).sin()) * wob;
        let dx = side_in * (clear + reach_x * (1.0 - fall)) + wiggle;
        let dy = -rmax * (1.0 - fall);
        Some((dx, dy))
    } else {
        let d = (u - 0.80) / 0.20;
        let loops = 2.0;
        let a = side_in * FRAC_PI_2 + TAU * loops * d;
        let r = clear * (1.0 - ss(d));
        Some((a.cos() * r, a.sin() * r * 0.6 - 1.0))
    }
}
