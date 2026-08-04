//! The forage scene: a cartoony side-on portrait of a single overworld tile —
//! the plant in bloom there, drawn differently for each kind of flora — with
//! the colony's bees buzzing around its flowers. It is purely something nice to
//! look at; it reads the simulation and changes nothing.

use std::f32::consts::TAU;

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, pos2, vec2};

use crate::App;
use crate::sim::flora::GrowthForm;
use crate::sim::world::FlowerPatch;

use super::overlay;
use super::palette::{lerp, terrain_color};

/// Cheap deterministic hash of `n` into `0.0..1.0`.
fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(2_654_435_761);
    x ^= x >> 15;
    x = x.wrapping_mul(2_246_822_519);
    x ^= x >> 13;
    (x as f32) / (u32::MAX as f32)
}

/// A stable pseudo-random `0.0..1.0` for stream `i` of a scene seeded by `seed`,
/// so a tile's plant looks the same every frame while differing tile to tile.
fn rnd(seed: u32, i: u32) -> f32 {
    hash01(seed.wrapping_add(i.wrapping_mul(2_654_435_761)))
}

/// Dim a colour toward night as `light` (0..1) falls, keeping a little
/// visibility even at midnight so the scene never goes fully black.
fn shade(c: Color32, light: f32) -> Color32 {
    lerp(Color32::from_rgb(14, 17, 30), c, light.clamp(0.28, 1.0))
}

/// Draw the forage scene for the currently selected resource tile.
pub fn draw_forage(ui: &mut egui::Ui, app: &App) {
    let (tx, ty) = app.resource_tile.unwrap_or(app.cursor);
    let time = ui.input(|i| i.time);
    let avail = ui.available_size();
    let (resp, painter) = ui.allocate_painter(avail, Sense::hover());
    let rect = resp.rect;

    let light = app.clock.light();
    let horizon = rect.top() + rect.height() * 0.6;
    let seed = (tx as u32).wrapping_mul(73_856_093) ^ (ty as u32).wrapping_mul(19_349_663);

    draw_sky(&painter, rect, horizon, light);

    let tile = app.world.get(tx, ty).cloned();
    let terrain = tile.as_ref().map(|t| t.terrain);
    let ground_base = terrain.map(terrain_color).unwrap_or(Color32::from_rgb(96, 150, 74));
    draw_ground(&painter, rect, horizon, light, ground_base);

    let explored = tile.as_ref().map(|t| t.explored).unwrap_or(false);
    let patch = tile.as_ref().and_then(|t| t.flowers);

    if !explored {
        centre_note(&painter, rect, "Unexplored — send a scout here first");
    } else if let Some(patch) = patch {
        let anchors = draw_plant(&painter, rect, horizon, &patch, seed, light);
        let bees = app.current_hive().bees_on_tile((tx, ty));
        draw_bees(&painter, &anchors, bees, seed, time);
    } else {
        centre_note(&painter, rect, "No flowers on this tile");
    }

    // Title strip.
    let terrain_name = terrain.map(|t| t.name()).unwrap_or("?");
    let bees = app.current_hive().bees_on_tile((tx, ty));
    let title = match patch {
        Some(p) => format!(
            "Forage · ({tx}, {ty}) · {} · {} · {bees} bees",
            terrain_name,
            p.species.name()
        ),
        None => format!("Forage · ({tx}, {ty}) · {terrain_name}"),
    };
    painter.text(
        rect.left_top() + vec2(8.0, 6.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(14.0),
        Color32::from_rgb(235, 224, 200),
    );
    painter.text(
        rect.left_bottom() + vec2(8.0, -20.0),
        Align2::LEFT_BOTTOM,
        "s / Esc — back to the map",
        FontId::proportional(12.0),
        Color32::from_rgb(200, 206, 220),
    );

    // Weather drawn in front, matching the map.
    overlay::precip(&painter, rect, app.weather().sky, time);
}

fn draw_sky(painter: &Painter, rect: Rect, horizon: f32, light: f32) {
    let top_day = Color32::from_rgb(92, 148, 224);
    let hor_day = Color32::from_rgb(196, 216, 232);
    let night = Color32::from_rgb(12, 16, 40);
    let bands = 20;
    for b in 0..bands {
        let f = b as f32 / (bands as f32 - 1.0);
        let day = lerp(top_day, hor_day, f);
        let col = lerp(night, day, light.clamp(0.14, 1.0));
        let y0 = rect.top() + (horizon - rect.top()) * (b as f32 / bands as f32);
        let y1 = rect.top() + (horizon - rect.top()) * ((b + 1) as f32 / bands as f32);
        painter.rect_filled(
            Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.right(), y1)),
            0.0,
            col,
        );
    }
}

fn draw_ground(painter: &Painter, rect: Rect, horizon: f32, light: f32, base: Color32) {
    let col = shade(base, light);
    painter.rect_filled(
        Rect::from_min_max(pos2(rect.left(), horizon), rect.right_bottom()),
        0.0,
        col,
    );
}

fn centre_note(painter: &Painter, rect: Rect, text: &str) {
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(18.0),
        Color32::from_rgb(228, 230, 240),
    );
}

/// Draw the plant for `patch` and return the blossom anchor points the bees
/// should buzz around.
fn draw_plant(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: &FlowerPatch,
    seed: u32,
    light: f32,
) -> Vec<Pos2> {
    match patch.species.form() {
        GrowthForm::Tree => draw_tree(painter, rect, horizon, patch, seed, light),
        GrowthForm::Bush => draw_bush(painter, rect, horizon, patch, seed, light),
        GrowthForm::Rows => draw_rows(painter, rect, horizon, patch, seed, light),
        GrowthForm::Meadow => draw_meadow(painter, rect, horizon, patch, seed, light),
    }
}

fn bloom_color(patch: &FlowerPatch, light: f32) -> Color32 {
    let (r, g, b) = patch.color;
    shade(Color32::from_rgb(r, g, b), light)
}

/// A flowering tree: trunk, a blobby canopy tinted per species (golden wattle,
/// blue-grey gum, rainforest leatherwood, fresh orchard green) and a scatter of
/// blossoms in the species' colour.
fn draw_tree(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: &FlowerPatch,
    seed: u32,
    light: f32,
) -> Vec<Pos2> {
    let cx = rect.center().x;
    let ground = horizon;
    let span = rect.width().min(rect.height());
    let trunk_top = ground - rect.height() * 0.34;
    let tw = (rect.width() * 0.018).max(6.0);
    painter.rect_filled(
        Rect::from_min_max(pos2(cx - tw, trunk_top), pos2(cx + tw, ground)),
        0.0,
        shade(Color32::from_rgb(96, 68, 44), light),
    );

    let canopy = pos2(cx, trunk_top - span * 0.08);
    let cr = (span * 0.2).max(28.0);
    let green = patch
        .species
        .canopy_tint()
        .map(|(r, g, b)| Color32::from_rgb(r, g, b))
        .unwrap_or(Color32::from_rgb(66, 132, 72));
    let green = shade(green, light);
    for i in 0..8 {
        let ang = rnd(seed, i) * TAU;
        let d = rnd(seed, i + 50) * cr * 0.75;
        let c = canopy + vec2(ang.cos() * d, ang.sin() * d * 0.7);
        painter.circle_filled(c, cr * (0.6 + 0.4 * rnd(seed, i + 90)), green);
    }

    let bloss = bloom_color(patch, light);
    let count = (18.0 + patch.density * 60.0) as u32;
    let mut anchors = Vec::new();
    for i in 0..count {
        let ang = rnd(seed, i + 200) * TAU;
        let d = rnd(seed, i + 300).sqrt() * cr;
        let p = canopy + vec2(ang.cos() * d, ang.sin() * d * 0.7);
        painter.circle_filled(p, (cr * 0.05).max(2.0), bloss);
        if i % 3 == 0 {
            anchors.push(p);
        }
    }
    anchors
}

/// A low, wide, thorny bramble: a tangled dark mound, arching canes with
/// thorns, and pale mauve blossoms with the odd dark berry.
fn draw_bush(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: &FlowerPatch,
    seed: u32,
    light: f32,
) -> Vec<Pos2> {
    let cx = rect.center().x;
    let ground = horizon;
    let bw = rect.width() * 0.55;
    let bh = rect.height() * 0.3;
    let centre = pos2(cx, ground - bh * 0.35);
    let dark = shade(Color32::from_rgb(38, 74, 44), light);
    for i in 0..14 {
        let a = rnd(seed, i) * TAU;
        let d = rnd(seed, i + 30);
        let c = centre + vec2(a.cos() * bw * 0.5 * d, a.sin() * bh * 0.6 * d);
        painter.circle_filled(c, bh * 0.4 * (0.5 + 0.5 * rnd(seed, i + 60)), dark);
    }

    let cane = Stroke::new(2.0, shade(Color32::from_rgb(74, 52, 40), light));
    for i in 0..9 {
        let x0 = cx - bw * 0.5 + bw * (i as f32 / 8.0);
        let base = pos2(x0, ground);
        let tip = base + vec2((rnd(seed, i + 80) - 0.5) * 44.0, -bh * (0.8 + 0.6 * rnd(seed, i + 90)));
        painter.line_segment([base, tip], cane);
        let mid = pos2((base.x + tip.x) * 0.5, (base.y + tip.y) * 0.5);
        painter.line_segment([mid, mid + vec2(4.0, -4.0)], cane);
        painter.line_segment([mid, mid + vec2(-4.0, -4.0)], cane);
    }

    let bloss = bloom_color(patch, light);
    let berry = shade(Color32::from_rgb(40, 20, 50), light);
    let count = (16.0 + patch.density * 40.0) as u32;
    let mut anchors = Vec::new();
    for i in 0..count {
        let a = rnd(seed, i + 120) * TAU;
        let d = rnd(seed, i + 140);
        let p = centre + vec2(a.cos() * bw * 0.5 * d, a.sin() * bh * 0.7 * d);
        if i % 4 == 0 {
            painter.circle_filled(p, (bh * 0.06).max(2.0), berry);
        } else {
            painter.circle_filled(p, (bh * 0.05).max(2.0), bloss);
            anchors.push(p);
        }
    }
    anchors
}

/// Neat cultivated rows of a crop (lavender, poppies, tulips) receding toward
/// the horizon, nearer rows drawn larger.
fn draw_rows(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: &FlowerPatch,
    _seed: u32,
    light: f32,
) -> Vec<Pos2> {
    let bloss = bloom_color(patch, light);
    let stem = shade(Color32::from_rgb(60, 110, 60), light);
    let nrows = 6;
    let mut anchors = Vec::new();
    for r in 0..nrows {
        let f = r as f32 / (nrows as f32 - 1.0);
        let y = horizon + (rect.bottom() - horizon) * (0.1 + 0.85 * f);
        let scale = 0.5 + f;
        let per = (10.0 + f * 14.0) as u32;
        for c in 0..per {
            let x = rect.left()
                + rect.width() * ((c as f32 + 0.5 * (r % 2) as f32) / per as f32);
            let stem_h = 10.0 * scale;
            painter.line_segment(
                [pos2(x, y), pos2(x, y - stem_h)],
                Stroke::new((1.5 * scale).max(1.0), stem),
            );
            let top = pos2(x, y - stem_h);
            painter.circle_filled(top, (3.0 * scale).max(1.5), bloss);
            if (r * 7 + c) % 3 == 0 {
                anchors.push(top);
            }
        }
    }
    anchors
}

/// An open grassy meadow dotted with low flowers (clover, wildflowers),
/// scattered across the ground with nearer flowers a little larger.
fn draw_meadow(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: &FlowerPatch,
    seed: u32,
    light: f32,
) -> Vec<Pos2> {
    let bloss = bloom_color(patch, light);
    let stem = shade(Color32::from_rgb(70, 120, 64), light);
    let count = (40.0 + patch.density * 80.0) as u32;
    let mut anchors = Vec::new();
    for i in 0..count {
        let fx = rnd(seed, i);
        let fy = rnd(seed, i + 500);
        let y = horizon + (rect.bottom() - horizon) * (0.08 + 0.9 * fy);
        let scale = 0.5 + fy;
        let x = rect.left() + rect.width() * fx;
        painter.line_segment(
            [pos2(x, y), pos2(x, y - 8.0 * scale)],
            Stroke::new((1.2 * scale).max(0.8), stem),
        );
        let top = pos2(x, y - 8.0 * scale);
        painter.circle_filled(top, (2.6 * scale).max(1.5), bloss);
        if i % 3 == 0 {
            anchors.push(top);
        }
    }
    anchors
}

/// Draw up to a capped number of bees looping around the blossom anchors,
/// animated by the wall clock so they buzz about continuously.
fn draw_bees(painter: &Painter, anchors: &[Pos2], count: usize, seed: u32, time: f64) {
    if anchors.is_empty() {
        return;
    }
    let shown = count.min(80) as u32;
    let body = Color32::from_rgb(24, 18, 8);
    let stripe = Color32::from_rgb(250, 210, 70);
    let wing = Color32::from_rgba_unmultiplied(230, 240, 255, 150);
    for i in 0..shown {
        let a = anchors[i as usize % anchors.len()];
        let phase = rnd(seed, i + 900) * TAU;
        let sp = 1.2 + rnd(seed, i + 700) * 1.8;
        let radx = 10.0 + rnd(seed, i + 710) * 16.0;
        let t = time as f32 * sp + phase;
        let p = pos2(a.x + t.cos() * radx, a.y + (t * 1.3).sin() * radx * 0.55);
        let flick = ((t * 22.0).sin() * 1.6).abs() + 1.4;
        painter.circle_filled(pos2(p.x, p.y - 2.0), flick, wing);
        painter.circle_filled(p, 3.0, body);
        painter.circle_filled(p, 1.9, stripe);
    }
}
