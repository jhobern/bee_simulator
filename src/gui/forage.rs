//! The forage scene: a cartoony side-on portrait of a single overworld tile —
//! the plant in bloom there, drawn differently for each kind of flora, or a
//! watering hole for a water tile — with the colony's bees buzzing around its
//! flowers (or alighting on its rocks and lily pads to drink), joined in season
//! by Tasmania's native bees, hoverflies and butterflies. It is purely
//! something nice to look at; it reads the simulation and changes nothing.

mod pollinators;

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};

use crate::App;
use crate::sim::flora::GrowthForm;
use crate::sim::world::{FlowerPatch, Terrain};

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

/// Draw the forage scene for the currently selected resource tile. `sub_tick`
/// (0..1) is how far the wall clock has advanced toward the next simulation
/// tick, so inbound foragers' landing times are judged between ticks too.
pub fn draw_forage(ui: &mut egui::Ui, app: &App, sub_tick: f32) {
    let (tx, ty) = app.resource_tile.unwrap_or(app.cursor);
    let time = ui.input(|i| i.time) as f32;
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
    // A flowering site keeps its patch year-round; it only reads as *in bloom*
    // (blossoms + working bees) while its plant is in season this month. Out of
    // season the plant is still drawn — in its right form — but bare.
    let blooming = patch.as_ref().is_some_and(|f| f.in_bloom(app.clock.month()));

    if !explored {
        centre_note(&painter, rect, "Unexplored — send a scout here first");
    } else {
        // Pick the scene from the flora growing here; with no flowers fall back
        // to the terrain so a forest still shows trees and open ground a meadow.
        let anchors =
            draw_scene(&painter, rect, horizon, patch.as_ref(), blooming, terrain, seed, light);

        // Bees only work a tile that is actually blooming; when it is, seat the
        // residents on its blossoms and animate foragers gliding in and out.
        // Water tiles are worked whenever explored — foragers collect water to
        // cool the nest and dilute stores — so they too get their busy crowd.
        if blooming || terrain == Some(Terrain::Water) {
            // The flights in and out are timed on the wall clock by a tracker
            // kept between frames, not by the simulation's legs.
            let id = egui::Id::new("forage_flights");
            let mut flights: Flights = ui.data_mut(|d| std::mem::take(d.get_temp_mut_or_default(id)));
            flights.update(
                (tx, ty),
                ui.input(|i| i.time),
                &super::bees_resting(app, (tx, ty)),
                &super::bees_inbound(app, (tx, ty), sub_tick),
                &super::pollen_loads(app, (tx, ty)),
            );
            let stage = Stage::new(rect, horizon, &anchors, time, light);
            // Native visitors only work flowers — the watering hole is left to
            // the honeybees.
            if blooming && let Some(patch) = patch.as_ref() {
                let weather = app.weather();
                let mood = pollinators::Mood {
                    month: app.clock.month(),
                    temp: weather.temperature(&app.clock),
                    sky: weather.sky,
                    light,
                    density: patch.density,
                };
                pollinators::draw(&painter, &stage, &mood, seed);
            }
            draw_bees(&painter, &stage, &flights);
            ui.data_mut(|d| d.insert_temp(id, flights));
        }
    }

    // Title strip.
    let terrain_name = terrain.map(|t| t.name()).unwrap_or("?");
    let bees = super::bees_on_tile(app, (tx, ty));
    let title = match &patch {
        Some(p) if blooming => format!(
            "Forage · ({tx}, {ty}) · {} · {} · {bees} bees",
            terrain_name,
            p.species.name()
        ),
        Some(p) => format!(
            "Forage · ({tx}, {ty}) · {} · {} (dormant)",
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
    overlay::precip(&painter, rect, app.weather().sky, time as f64);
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

/// Draw the scene for this tile and return the blossom anchor points the bees
/// work. The scene is chosen from the flora in bloom here; with no flowers it
/// falls back to the terrain, so a forest tile still shows trees and open ground
/// a grassy meadow. `patch` sets the plant's form and look even when it is out
/// of season; `blooming` gates the blossoms — when it is false the plant is
/// drawn bare (no blossoms) and no anchors are returned, so an off-season field
/// reads as bare bramble/bare trees rather than sprouting flowers.
#[allow(clippy::too_many_arguments)]
fn draw_scene(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    terrain: Option<Terrain>,
    seed: u32,
    light: f32,
) -> Vec<Perch> {
    // Water isn't foraged for nectar — bees collect water here — so it gets its
    // own watering-hole scene rather than a plant, whatever (if anything) grows.
    if terrain == Some(Terrain::Water) {
        return draw_water(painter, rect, horizon, seed, light);
    }
    let form = patch.map(|p| p.species.form()).unwrap_or(match terrain {
        Some(Terrain::Forest) => GrowthForm::Tree,
        _ => GrowthForm::Meadow,
    });
    match form {
        GrowthForm::Tree => draw_forest(painter, rect, horizon, patch, blooming, seed, light),
        GrowthForm::Bush => draw_bush(painter, rect, horizon, patch, blooming, seed, light),
        GrowthForm::Rows => draw_rows(painter, rect, horizon, patch, blooming, seed, light),
        GrowthForm::Meadow => draw_meadow(painter, rect, horizon, patch, blooming, seed, light),
    }
}

fn bloom_color(patch: &FlowerPatch, light: f32) -> Color32 {
    let (r, g, b) = patch.color;
    shade(Color32::from_rgb(r, g, b), light)
}

/// A little forest: a receding back row of small, dim trees, a mid row flanking
/// the centre and one big main tree, so a wooded tile reads as a stand of trees
/// rather than a lone specimen. Each tree wears the species' canopy tint and,
/// when the tile is in bloom, a scatter of blossoms; the mid and main trees'
/// blossoms are returned as the anchors the bees work.
fn draw_forest(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    seed: u32,
    light: f32,
) -> Vec<Perch> {
    let ground = horizon;
    let span = rect.width().min(rect.height());
    let tint = patch
        .and_then(|p| p.species.canopy_tint())
        .map(|(r, g, b)| Color32::from_rgb(r, g, b))
        .unwrap_or(Color32::from_rgb(66, 132, 72));
    let mut anchors = Vec::new();

    // Distant back row, small and dim, just above the horizon.
    let bg = 7;
    for i in 0..bg {
        let f = (i as f32 + 0.5) / bg as f32;
        let x = rect.left() + rect.width() * (0.04 + 0.92 * f);
        let h = rect.height() * (0.12 + 0.05 * rnd(seed, i + 410));
        let cr = (span * 0.09).max(12.0) * (0.8 + 0.4 * rnd(seed, i + 420));
        let bl = light * 0.7;
        draw_one_tree(
            painter, x, ground, h, cr, tint, patch, blooming, seed ^ i.wrapping_mul(1009), bl,
            None, &mut anchors,
        );
    }

    // Mid row flanking the centre, bearing blossoms the bees can work.
    for (k, &fx) in [0.2f32, 0.8, 0.34, 0.66].iter().enumerate() {
        let i = k as u32;
        let x = rect.left() + rect.width() * fx;
        let h = rect.height() * (0.22 + 0.05 * rnd(seed, i + 430));
        let cr = (span * 0.14).max(20.0);
        let bl = light * 0.9;
        draw_one_tree(
            painter, x, ground, h, cr, tint, patch, blooming,
            seed.wrapping_add(i.wrapping_mul(2003)), bl, Some(0.75), &mut anchors,
        );
    }

    // The main tree, front and centre, heaviest with blossom.
    let cx = rect.center().x;
    let h = rect.height() * 0.34;
    let cr = (span * 0.2).max(28.0);
    draw_one_tree(
        painter, cx, ground, h, cr, tint, patch, blooming, seed, light, Some(1.0), &mut anchors,
    );

    anchors
}

/// Draw a single tree — trunk, a blobby canopy in `tint` and, when `patch` is
/// blooming, a scatter of its blossoms — appending blossom anchors when
/// `bear_anchors` is set. `light` dims the whole tree, so callers can push
/// background trees back with a lower value.
#[allow(clippy::too_many_arguments)]
fn draw_one_tree(
    painter: &Painter,
    cx: f32,
    ground: f32,
    height: f32,
    canopy_r: f32,
    tint: Color32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    seed: u32,
    light: f32,
    perch_scale: Option<f32>,
    anchors: &mut Vec<Perch>,
) {
    let tw = (canopy_r * 0.16).max(2.0);
    let trunk_top = ground - height;
    painter.rect_filled(
        Rect::from_min_max(pos2(cx - tw, trunk_top), pos2(cx + tw, ground)),
        0.0,
        shade(Color32::from_rgb(96, 68, 44), light),
    );

    let canopy = pos2(cx, trunk_top - canopy_r * 0.4);
    let green = shade(tint, light);
    for i in 0..8 {
        let ang = rnd(seed, i) * TAU;
        let d = rnd(seed, i + 50) * canopy_r * 0.75;
        let c = canopy + vec2(ang.cos() * d, ang.sin() * d * 0.7);
        painter.circle_filled(c, canopy_r * (0.55 + 0.4 * rnd(seed, i + 90)), green);
    }

    if let Some(patch) = patch.filter(|_| blooming) {
        let bloss = bloom_color(patch, light);
        let count = (10.0 + patch.density * 44.0) as u32;
        for i in 0..count {
            let ang = rnd(seed, i + 200) * TAU;
            let d = rnd(seed, i + 300).sqrt() * canopy_r;
            let p = canopy + vec2(ang.cos() * d, ang.sin() * d * 0.7);
            painter.circle_filled(p, (canopy_r * 0.06).max(1.5), bloss);
            if let Some(scale) = perch_scale.filter(|_| i % 3 == 0) {
                anchors.push(Perch { pos: p, scale });
            }
        }
    }
}

/// A low, wide, thorny bramble: a tangled dark mound, arching canes with
/// thorns, and (when in bloom) pale mauve blossoms with the odd dark berry.
fn draw_bush(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    seed: u32,
    light: f32,
) -> Vec<Perch> {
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

    let mut anchors = Vec::new();
    if let Some(patch) = patch.filter(|_| blooming) {
        let bloss = bloom_color(patch, light);
        let berry = shade(Color32::from_rgb(40, 20, 50), light);
        let count = (16.0 + patch.density * 40.0) as u32;
        for i in 0..count {
            let a = rnd(seed, i + 120) * TAU;
            let d = rnd(seed, i + 140);
            let p = centre + vec2(a.cos() * bw * 0.5 * d, a.sin() * bh * 0.7 * d);
            if i % 4 == 0 {
                painter.circle_filled(p, (bh * 0.06).max(2.0), berry);
            } else {
                painter.circle_filled(p, (bh * 0.05).max(2.0), bloss);
                // Blossoms low on the mound sit nearer the viewer.
                let near = ((p.y - centre.y) / bh + 0.5).clamp(0.0, 1.0);
                anchors.push(Perch { pos: p, scale: 0.85 + 0.25 * near });
            }
        }
    }
    anchors
}

/// Neat cultivated rows of a crop (lavender, poppies, tulips) receding toward
/// the horizon, nearer rows drawn larger. Blossom tops appear only when the
/// tile is in bloom.
fn draw_rows(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    _seed: u32,
    light: f32,
) -> Vec<Perch> {
    let bloss = patch.filter(|_| blooming).map(|p| bloom_color(p, light));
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
            if let Some(bloss) = bloss {
                painter.circle_filled(top, (3.0 * scale).max(1.5), bloss);
                if (r * 7 + c) % 3 == 0 {
                    anchors.push(Perch { pos: top, scale: 0.55 + 0.6 * f });
                }
            }
        }
    }
    anchors
}

/// An open grassy meadow: tufts of grass scattered across the ground, topped
/// with low flowers (clover, wildflowers) when the tile is in bloom. This is
/// also the fallback for any unwooded tile with no flowers, so bare grassland
/// still reads as a field rather than an empty plain.
fn draw_meadow(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    patch: Option<&FlowerPatch>,
    blooming: bool,
    seed: u32,
    light: f32,
) -> Vec<Perch> {
    let bloss = patch.filter(|_| blooming).map(|p| bloom_color(p, light));
    let stem = shade(Color32::from_rgb(70, 120, 64), light);
    let count = (40.0 + patch.map(|p| p.density).unwrap_or(0.5) * 80.0) as u32;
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
        if let Some(bloss) = bloss {
            painter.circle_filled(top, (2.6 * scale).max(1.5), bloss);
            if i % 3 == 0 {
                anchors.push(Perch { pos: top, scale: 0.55 + 0.6 * fy });
            }
        }
    }
    anchors
}

/// A filled ellipse (egui has no primitive for one), used for the flatter
/// shapes of the watering hole — rock domes and lily pads read wrong as circles.
fn fill_ellipse(painter: &Painter, center: Pos2, rx: f32, ry: f32, fill: Color32) {
    let n = 20;
    let pts: Vec<Pos2> = (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * TAU;
            pos2(center.x + a.cos() * rx, center.y + a.sin() * ry)
        })
        .collect();
    painter.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
}

/// A watering hole: still water beneath the sky, with a reedy far bank, a few
/// surface ripples, and rocks and lily pads breaking the surface. Bees gather
/// water here (to cool the nest and thin their stores) rather than nectar, so
/// the perches — the rock tops and pads they alight on to drink — are what the
/// bees work; those points are returned as the anchors.
fn draw_water(painter: &Painter, rect: Rect, horizon: f32, seed: u32, light: f32) -> Vec<Perch> {
    let deep = shade(Color32::from_rgb(38, 92, 146), light);
    let shallow = shade(Color32::from_rgb(92, 156, 198), light);
    // Brighter, sky-catching water at the far shore fading to deeper foreground.
    let bands = 16;
    for b in 0..bands {
        let f = b as f32 / (bands as f32 - 1.0);
        let col = lerp(shallow, deep, f);
        let y0 = horizon + (rect.bottom() - horizon) * (b as f32 / bands as f32);
        let y1 = horizon + (rect.bottom() - horizon) * ((b + 1) as f32 / bands as f32);
        painter.rect_filled(
            Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.right(), y1)),
            0.0,
            col,
        );
    }

    // A reedy far bank standing along the waterline.
    let reed = shade(Color32::from_rgb(74, 122, 66), light);
    for i in 0..44u32 {
        let x = rect.left() + rect.width() * rnd(seed, i + 900);
        let h = 5.0 + 12.0 * rnd(seed, i + 940);
        let lean = (rnd(seed, i + 960) - 0.5) * 3.0;
        painter.line_segment(
            [pos2(x, horizon + 1.0), pos2(x + lean, horizon - h)],
            Stroke::new(1.4, reed),
        );
    }

    // Gentle ripple lines catching the light across the surface.
    let ripple = shade(Color32::from_rgb(158, 200, 226), light);
    for i in 0..28u32 {
        let fy = rnd(seed, i + 1000);
        let y = horizon + (rect.bottom() - horizon) * (0.12 + 0.84 * fy);
        let w = rect.width() * (0.05 + 0.13 * rnd(seed, i + 1020));
        let x = rect.left() + rect.width() * rnd(seed, i + 1040);
        painter.line_segment([pos2(x, y), pos2(x + w, y)], Stroke::new(1.0, ripple));
    }

    // Rocks and lily pads breaking the surface — the bees' perches. Nearer ones
    // (lower in the frame) are drawn larger for a little depth.
    let mut anchors = Vec::new();
    let perches = 7u32;
    for i in 0..perches {
        let slot = (i as f32 + 0.5) / perches as f32;
        let x = rect.left() + rect.width() * (slot + (rnd(seed, i + 1100) - 0.5) * 0.1).clamp(0.05, 0.95);
        let depth = 0.18 + 0.72 * rnd(seed, i + 1120);
        let y = horizon + (rect.bottom() - horizon) * depth;
        let s = 0.7 + 1.0 * depth;
        if rnd(seed, i + 1140) < 0.5 {
            // A rounded rock with a wet base shadow; the bee perches on its crown.
            let rw = 15.0 * s;
            let rh = 9.0 * s;
            let base = shade(Color32::from_rgb(70, 104, 130), light);
            let rock = shade(Color32::from_rgb(122, 122, 130), light);
            let rock_hi = shade(Color32::from_rgb(158, 158, 166), light);
            fill_ellipse(painter, pos2(x, y + rh * 0.35), rw * 1.05, rh * 0.5, base);
            fill_ellipse(painter, pos2(x, y), rw, rh, rock);
            fill_ellipse(painter, pos2(x - rw * 0.25, y - rh * 0.25), rw * 0.4, rh * 0.35, rock_hi);
            anchors.push(Perch { pos: pos2(x, y - rh * 0.6), scale: 0.75 * s });
        } else {
            // A flat lily pad, sometimes bearing a little bloom to alight beside.
            let pw = 16.0 * s;
            let ph = pw * 0.42;
            let pad = shade(Color32::from_rgb(66, 148, 84), light);
            let pad_dk = shade(Color32::from_rgb(44, 112, 66), light);
            fill_ellipse(painter, pos2(x, y), pw, ph, pad);
            // A wedge notch, drawn in the water colour, gives the classic pad cut.
            let notch = shade(Color32::from_rgb(92, 156, 198), light);
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(x, y),
                    pos2(x + pw * 0.95, y - ph * 0.45),
                    pos2(x + pw * 0.95, y + ph * 0.45),
                ],
                notch,
                Stroke::NONE,
            ));
            painter.add(Shape::closed_line(
                {
                    let n = 18;
                    (0..n)
                        .map(|k| {
                            let a = k as f32 / n as f32 * TAU;
                            pos2(x + a.cos() * pw, y + a.sin() * ph)
                        })
                        .collect::<Vec<_>>()
                },
                Stroke::new(1.0, pad_dk),
            ));
            if rnd(seed, i + 1160) < 0.5 {
                let bloom = shade(Color32::from_rgb(240, 236, 246), light);
                painter.circle_filled(pos2(x - pw * 0.35, y - ph * 0.2), (2.4 * s).max(1.6), bloom);
            }
            anchors.push(Perch { pos: pos2(x, y - ph * 0.7), scale: 0.75 * s });
        }
    }
    anchors
}


/// A spot a visitor can settle on — a blossom, a rock crown, a lily pad — and
/// how big a bee there is drawn, so bees on far trees and back rows read as
/// smaller (and a touch dimmer) than those on the nearest flowers.
#[derive(Clone, Copy)]
struct Perch {
    pos: Pos2,
    scale: f32,
}

/// The shared stage every visitor plays on: the perches, each perch's little
/// round of nearby perches, and the frame's clock and light.
struct Stage {
    rect: Rect,
    perches: Vec<Perch>,
    routes: Vec<Vec<usize>>,
    time: f32,
    light: f32,
}

impl Stage {
    fn new(rect: Rect, horizon: f32, anchors: &[Perch], time: f32, light: f32) -> Self {
        // Fall back to a spot just above the ground if the plant somehow bears
        // no blossoms.
        let perches = if anchors.is_empty() {
            vec![Perch { pos: pos2(rect.center().x, horizon - 12.0), scale: 1.0 }]
        } else {
            anchors.to_vec()
        };
        let routes = (0..perches.len()).map(|h| nearby_blossoms(&perches, h)).collect();
        Self { rect, perches, routes, time, light }
    }

    /// A point off the top of the frame where a visitor enters or leaves.
    fn sky_pt(&self, seed: u64) -> Pos2 {
        pos2(self.rect.left() + self.rect.width() * h(seed, 1), self.rect.top() - 12.0)
    }

    /// Where a visitor working the patch is right now. It tends its home perch
    /// plus the two nearest, sitting on each for its own while (`gait` sets the
    /// range, and every bee and every perch gets a different stay) and then
    /// hopping to the next in a little arc. Arrival, work and departure all key
    /// off this, so a visitor lands on, works and leaves from one and the same
    /// spot — no snapping to a fixed home flower.
    fn wander(&self, seed: u64, gait: &Gait) -> Spot {
        let route = &self.routes[(seed % self.perches.len() as u64) as usize];
        let legs = route.len();
        let mut dur = [(0.0f32, 0.0f32); 3];
        let mut cycle = 0.0;
        for (k, d) in dur.iter_mut().enumerate().take(legs) {
            let a = self.perches[route[k]].pos;
            let b = self.perches[route[(k + 1) % legs]].pos;
            let dwell = gait.dwell.0 + (gait.dwell.1 - gait.dwell.0) * h(seed, 40 + k as u64);
            let hop = if legs > 1 { ((a - b).length() / gait.speed).clamp(0.6, 2.5) } else { 0.0 };
            *d = (dwell, hop);
            cycle += dwell + hop;
        }
        let mut t = (self.time + h(seed, 7) * cycle).rem_euclid(cycle);
        let (mut perch, mut flying) = (self.perches[route[0]], 0.0);
        for (k, &(dwell, hop)) in dur.iter().enumerate().take(legs) {
            let cur = self.perches[route[k]];
            if t < dwell {
                perch = cur;
                break;
            }
            if t < dwell + hop {
                let nxt = self.perches[route[(k + 1) % legs]];
                let u = (t - dwell) / hop;
                let e = smoothstep(u);
                flying = (std::f32::consts::PI * u).sin();
                perch = Perch {
                    pos: cur.pos + (nxt.pos - cur.pos) * e - vec2(0.0, 12.0 * cur.scale * flying),
                    scale: cur.scale + (nxt.scale - cur.scale) * e,
                };
                break;
            }
            t -= dwell + hop;
        }
        // A settled bee only shuffles about its flower; in the air it buzzes.
        let amp = (gait.sit_buzz + (gait.fly_buzz - gait.sit_buzz) * flying) * perch.scale;
        let ph = h(seed, 9) * 100.0;
        let time = self.time;
        let buzz = vec2((time * 3.1 + ph).sin() * amp, (time * 2.4 + ph * 1.7).cos() * amp * 0.66);
        Spot { pos: perch.pos + buzz, scale: perch.scale, flying }
    }

    /// Where a visitor is on a flight between `sky` and the spot it works,
    /// with `t` running from 0 (off-frame in the sky) to 1 (settled); a
    /// departure is the same flight played backwards. The bee swoops in on a
    /// curve, slowing as it comes, hangs a moment over its flower, then drops
    /// onto it — rather than sliding down a straight line at constant speed.
    /// Returns the position and the drawing scale.
    fn approach(&self, sky: Pos2, land: Spot, t: f32, seed: u64) -> (Pos2, f32) {
        const CRUISE: f32 = 0.72;
        const SKY_SCALE: f32 = 1.1;
        let hover = land.pos - vec2(0.0, 16.0 * land.scale);
        if t < CRUISE {
            let u = 1.0 - (1.0 - t / CRUISE).powi(2);
            let swing = (h(seed, 11) - 0.5) * self.rect.width() * 0.25;
            let p1 = sky + vec2(swing, (hover.y - sky.y) * 0.2);
            let p2 = hover + vec2(swing * 0.4, -50.0 * land.scale);
            let pos = cubic(sky, p1, p2, hover, u);
            (pos, SKY_SCALE + (land.scale - SKY_SCALE) * u)
        } else {
            let v = (t - CRUISE) / (1.0 - CRUISE);
            let ph = h(seed, 13) * TAU;
            let time = self.time;
            let wobble = vec2((time * 7.0 + ph).sin() * 5.0, (time * 9.0 + ph).cos() * 2.5)
                * land.scale
                * (std::f32::consts::PI * v).sin();
            let drop = smoothstep(((v - 0.4) / 0.6).clamp(0.0, 1.0));
            (hover + (land.pos - hover) * drop + wobble, land.scale)
        }
    }
}

/// Where a visitor working the patch is drawn this frame, and how airborne it
/// is (0 sitting on a flower, up to 1 mid-hop between flowers).
#[derive(Clone, Copy)]
struct Spot {
    pos: Pos2,
    scale: f32,
    flying: f32,
}

/// How a kind of visitor works a patch.
struct Gait {
    /// Range of seconds it sits on one flower.
    dwell: (f32, f32),
    /// How fast it hops between flowers, in px/s.
    speed: f32,
    /// Jitter while sitting and while hopping, in px.
    sit_buzz: f32,
    fly_buzz: f32,
}

const HONEYBEE_GAIT: Gait = Gait { dwell: (1.5, 5.0), speed: 60.0, sit_buzz: 1.2, fly_buzz: 3.0 };

/// Seconds one honeybee takes to fly into or out of the scene, on the wall
/// clock — the same at every game speed and however short the sim's leg.
const FLIGHT_SECS: f32 = 3.0;

/// Seconds over which a crowd's members set off, so a group standing in for one
/// simulated forager trickles in and out one bee at a time.
const CROWD_SPREAD: f32 = 2.5;

/// Most simulated foragers shown at once (each drawn as a crowd). Whether a
/// forager is shown is settled when it first appears and never changes, so
/// the cap can't make bees pop in or out.
const MAX_SHOWN: usize = 60;

/// One simulated forager's visit as the scene animates it.
#[derive(Clone, Copy)]
struct Visit {
    /// Wall time its arrival flight began; `None` if it was already working the
    /// patch when the scene opened.
    arrive_at: Option<f64>,
    /// Wall time it began flying out, once the simulation has it gone.
    leave_at: Option<f64>,
    shown: bool,
    /// Pollen-basket fill, remembered so a homebound load doesn't vanish once
    /// the simulation stops reporting the bee on this tile.
    pollen: f32,
}

/// The honeybee visits on the scene's tile, kept between frames (in egui's temp
/// data) so flights run on the wall clock rather than the simulation's legs —
/// a sim hop to the next patch can be over in a tick, but the bee still takes
/// its time climbing out of view.
#[derive(Clone, Default)]
struct Flights {
    tile: Option<(i32, i32)>,
    last: f64,
    visits: HashMap<u64, Visit>,
    shown: usize,
}

impl Flights {
    /// Fold this frame's simulation state in: start arrival flights for bees
    /// about to land (or that landed unseen), start departure flights for bees
    /// the simulation no longer has here, and drop finished departures.
    fn update(
        &mut self,
        tile: (i32, i32),
        now: f64,
        resting: &[u64],
        inbound: &[(f32, u64)],
        pollen: &HashMap<u64, f32>,
    ) {
        // A fresh look at the tile (switched tile, or reopened the scene) seats
        // the bees already working it rather than flying them all in.
        let fresh = self.tile != Some(tile) || now - self.last > 0.5;
        if fresh {
            *self = Flights { tile: Some(tile), ..Default::default() };
        }
        self.last = now;
        let total = FLIGHT_SECS + CROWD_SPREAD;

        let mut here = HashSet::new();
        let mut add = |this: &mut Self, seed: u64, arrive_at: Option<f64>| {
            here.insert(seed);
            if let Some(v) = this.visits.get_mut(&seed) {
                if let Some(&p) = pollen.get(&seed) {
                    v.pollen = p;
                }
                return;
            }
            let shown = this.shown < MAX_SHOWN;
            this.shown += shown as usize;
            let pollen = pollen.get(&seed).copied().unwrap_or(0.0);
            this.visits.insert(seed, Visit { arrive_at, leave_at: None, shown, pollen });
        };
        for &seed in resting {
            add(self, seed, (!fresh).then_some(now));
        }
        // Start a landing about when the crowd's middle would touch down as the
        // simulation lands; opening the scene catches flights already under way.
        for &(secs, seed) in inbound {
            if secs <= FLIGHT_SECS + CROWD_SPREAD * 0.5 {
                let behind = if fresh { (FLIGHT_SECS + CROWD_SPREAD * 0.5 - secs) as f64 } else { 0.0 };
                add(self, seed, Some(now - behind));
            }
        }
        let mut gone = 0;
        self.visits.retain(|seed, v| {
            if !here.contains(seed) && v.leave_at.is_none() {
                v.leave_at = Some(now);
            }
            let done = v.leave_at.is_some_and(|l| now - l > total as f64);
            gone += (done && v.shown) as usize;
            !done
        });
        self.shown -= gone;
    }
}

fn draw_bees(painter: &Painter, stage: &Stage, flights: &Flights) {
    let now = stage.time as f64;
    for (&bseed, v) in flights.visits.iter().filter(|(_, v)| v.shown) {
        for seed in crowd(bseed) {
            // Each member sets off at its own moment within the spread.
            let delay = (h(seed, 3) * CROWD_SPREAD) as f64;
            let progress = |start: f64| ((now - start - delay) as f32 / FLIGHT_SECS).clamp(0.0, 1.0);
            let arrived = v.arrive_at.map_or(1.0, progress);
            let spot = stage.wander(seed, &HONEYBEE_GAIT);
            let pollen = v.pollen * (0.75 + 0.25 * h(seed, 21));
            let (p, scale) = match v.leave_at {
                Some(l) => {
                    let gone = progress(l);
                    // A member that hadn't yet set off when the bee left never
                    // landed; it just never shows.
                    if gone >= 1.0 || v.arrive_at.is_some_and(|a| l - a < delay) {
                        continue;
                    }
                    let away = seed ^ 0x5151_5151;
                    stage.approach(stage.sky_pt(away), spot, 1.0 - gone, away)
                }
                None if arrived <= 0.0 => continue,
                None if arrived < 1.0 => stage.approach(stage.sky_pt(seed), spot, arrived, seed),
                None => (spot.pos, spot.scale),
            };
            draw_bee(painter, stage, p, scale, seed, pollen);
        }
    }
}

/// Fewest and most bees drawn per simulated forager.
///
/// A tile's forage is worked by far more bees than the simulation tracks
/// individually, so each simulated forager is shown as a small knot of bees
/// working the same patch. The knot's size varies forager to forager (about
/// five on average) so the scene's head-count never steps in tidy multiples.
const CROWD_MIN: u64 = 2;
const CROWD_MAX: u64 = 8;

/// The identity seeds of the little group standing in for one simulated bee.
/// Every member is derived from the original seed, so the crowd is stable frame
/// to frame while each bee picks its own blossom, phase and wing flicker.
fn crowd(bseed: u64) -> impl Iterator<Item = u64> {
    let size = CROWD_MIN + (h(bseed, 17) * (CROWD_MAX - CROWD_MIN + 1) as f32) as u64;
    (0..size.min(CROWD_MAX)).map(move |k| {
        if k == 0 {
            bseed
        } else {
            bseed
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(k.wrapping_mul(0xBF58_476D_1CE4_E5B9))
                .rotate_left(17)
        }
    })
}

/// How dim a visitor drawn at `scale` is: night shading, plus a little haze
/// pushing the far, small ones back.
fn depth_light(stage: &Stage, scale: f32) -> f32 {
    stage.light * (0.8 + 0.2 * scale.min(1.0))
}

/// A single honeybee: a little striped body with a flickering wing and, on a
/// pollen forager, a pair of pollen baskets swelling with `pollen` (0..1).
fn draw_bee(painter: &Painter, stage: &Stage, p: Pos2, scale: f32, seed: u64, pollen: f32) {
    let light = depth_light(stage, scale);
    let body = shade(Color32::from_rgb(24, 18, 8), light);
    let stripe = shade(Color32::from_rgb(250, 210, 70), light);
    let wing = Color32::from_rgba_unmultiplied(230, 240, 255, (150.0 * light.max(0.4)) as u8);
    let ph = (seed & 0xff) as f32;
    let flick = (((stage.time * 22.0 + ph).sin() * 1.6).abs() + 1.4) * scale;
    painter.circle_filled(pos2(p.x, p.y - 2.0 * scale), flick, wing);
    painter.circle_filled(p, 3.0 * scale, body);
    painter.circle_filled(p, 1.9 * scale, stripe);
    if pollen > 0.05 {
        let r = (0.6 + 1.5 * pollen) * scale;
        let col = shade(Color32::from_rgb(236, 160, 40), light);
        painter.circle_filled(p + vec2(-1.9, 2.4) * scale, r, col);
        painter.circle_filled(p + vec2(1.9, 2.4) * scale, r, col);
    }
}

/// A visitor's little foraging round: its home perch plus the two nearest
/// others, so it wanders a tight cluster rather than zipping across the scene.
/// Falls back to just the home perch when the patch is too sparse.
fn nearby_blossoms(perches: &[Perch], home: usize) -> Vec<usize> {
    let mut route = vec![home];
    if perches.len() <= 1 {
        return route;
    }
    let hp = perches[home].pos;
    let mut others: Vec<usize> = (0..perches.len()).filter(|&i| i != home).collect();
    others.sort_by(|&a, &b| {
        let da = (perches[a].pos - hp).length_sq();
        let db = (perches[b].pos - hp).length_sq();
        da.total_cmp(&db)
    });
    route.extend(others.into_iter().take(2));
    route
}

/// A stable `0.0..1.0` for visitor `seed`, one independent stream per `salt`.
fn h(seed: u64, salt: u64) -> f32 {
    let x = seed.wrapping_add(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    hash01((x ^ (x >> 31) ^ (x >> 47)) as u32)
}

fn smoothstep(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

fn cubic(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, u: f32) -> Pos2 {
    let v = 1.0 - u;
    let w = [v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u];
    pos2(
        w[0] * p0.x + w[1] * p1.x + w[2] * p2.x + w[3] * p3.x,
        w[0] * p0.y + w[1] * p1.y + w[2] * p2.y + w[3] * p3.y,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const TILE: (i32, i32) = (3, 4);

    fn update(f: &mut Flights, now: f64, resting: &[u64], inbound: &[(f32, u64)]) {
        f.update(TILE, now, resting, inbound, &HashMap::new());
    }

    #[test]
    fn bees_already_working_are_seated_when_the_scene_opens() {
        let mut f = Flights::default();
        update(&mut f, 10.0, &[1, 2], &[]);
        assert!(f.visits.values().all(|v| v.arrive_at.is_none() && v.leave_at.is_none()));
    }

    #[test]
    fn departure_outlives_a_sim_leg_that_is_over_in_a_frame() {
        let mut f = Flights::default();
        update(&mut f, 0.0, &[7], &[]);
        // The simulation has the bee gone the very next frame…
        update(&mut f, 0.016, &[], &[]);
        assert_eq!(f.visits[&7].leave_at, Some(0.016));
        // …but the scene keeps flying it out on the wall clock.
        let total = (FLIGHT_SECS + CROWD_SPREAD) as f64;
        let mut now = 0.016;
        while now < total - 0.1 {
            now += 0.1;
            update(&mut f, now, &[], &[]);
        }
        assert!(f.visits.contains_key(&7));
        while now < total + 0.2 {
            now += 0.1;
            update(&mut f, now, &[], &[]);
        }
        assert!(!f.visits.contains_key(&7));
        assert_eq!(f.shown, 0);
    }

    #[test]
    fn arrival_starts_only_when_the_landing_is_near() {
        let mut f = Flights::default();
        update(&mut f, 0.0, &[], &[]);
        update(&mut f, 0.1, &[], &[(60.0, 9)]);
        assert!(f.visits.is_empty());
        update(&mut f, 0.2, &[], &[(1.0, 9)]);
        assert_eq!(f.visits[&9].arrive_at, Some(0.2));
        // Landing in the simulation doesn't restart or cut short the flight.
        update(&mut f, 0.3, &[9], &[]);
        assert_eq!(f.visits[&9].arrive_at, Some(0.2));
    }

    #[test]
    fn the_cap_is_decided_once_per_visit() {
        let mut f = Flights::default();
        let many: Vec<u64> = (0..MAX_SHOWN as u64 + 5).collect();
        update(&mut f, 0.0, &many, &[]);
        assert_eq!(f.visits.values().filter(|v| v.shown).count(), MAX_SHOWN);
        let hidden: Vec<u64> = f.visits.iter().filter(|(_, v)| !v.shown).map(|(s, _)| *s).collect();
        // One shown bee leaves; the hidden ones stay hidden rather than popping in.
        let shown_one = *f.visits.iter().find(|(_, v)| v.shown).unwrap().0;
        let rest: Vec<u64> = many.iter().copied().filter(|&s| s != shown_one).collect();
        update(&mut f, 0.1, &rest, &[]);
        assert!(hidden.iter().all(|s| !f.visits[s].shown));
    }
}
