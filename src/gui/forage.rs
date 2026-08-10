//! The forage scene: a cartoony side-on portrait of a single overworld tile —
//! the plant in bloom there, drawn differently for each kind of flora, or a
//! watering hole for a water tile — with the colony's bees buzzing around its
//! flowers (or alighting on its rocks and lily pads to drink). It is purely
//! something nice to look at; it reads the simulation and changes nothing.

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
/// tick, so foragers gliding into and out of the scene move smoothly rather
/// than hopping once per tick.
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
            let resting = super::bees_resting(app, (tx, ty));
            let arriving = super::bees_arriving(app, (tx, ty), sub_tick);
            let departing = super::bees_departing(app, (tx, ty), sub_tick);
            draw_bees(
                &painter, rect, horizon, &anchors, &resting, &arriving, &departing, time,
            );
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
) -> Vec<Pos2> {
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
) -> Vec<Pos2> {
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
            false, &mut anchors,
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
            seed.wrapping_add(i.wrapping_mul(2003)), bl, true, &mut anchors,
        );
    }

    // The main tree, front and centre, heaviest with blossom.
    let cx = rect.center().x;
    let h = rect.height() * 0.34;
    let cr = (span * 0.2).max(28.0);
    draw_one_tree(
        painter, cx, ground, h, cr, tint, patch, blooming, seed, light, true, &mut anchors,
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
    bear_anchors: bool,
    anchors: &mut Vec<Pos2>,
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
            if bear_anchors && i % 3 == 0 {
                anchors.push(p);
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
                anchors.push(p);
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
) -> Vec<Pos2> {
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
                    anchors.push(top);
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
) -> Vec<Pos2> {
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
                anchors.push(top);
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
fn draw_water(painter: &Painter, rect: Rect, horizon: f32, seed: u32, light: f32) -> Vec<Pos2> {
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
            anchors.push(pos2(x, y - rh * 0.6));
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
            anchors.push(pos2(x, y - ph * 0.7));
        }
    }
    anchors
}


/// `resting`, `arriving` and `departing` are the pooled bee sets from every
/// hive; `time` (seconds) drives the continuous buzz and cluster wander, while
/// `sub_tick` smooths the sim-derived arrival/departure progress between ticks.
#[allow(clippy::too_many_arguments)]
fn draw_bees(
    painter: &Painter,
    rect: Rect,
    horizon: f32,
    anchors: &[Pos2],
    resting: &[u64],
    arriving: &[(f32, u64)],
    departing: &[(f32, u64)],
    time: f32,
) {
    // Where bees land, rest and lift off; fall back to a spot just above the
    // ground if the plant somehow bears no blossoms.
    let landing: Vec<Pos2> = if anchors.is_empty() {
        vec![pos2(rect.center().x, horizon - 12.0)]
    } else {
        anchors.to_vec()
    };

    // A resting bee's position: it tends its home blossom plus the two nearest,
    // dwelling on one a while then gliding to the next, with a small buzz. All
    // three roles key off this so a forager glides onto, works, and lifts off
    // the very blossom it will settle on — no snapping to a fixed home flower.
    let rest_anchor = |bseed: u64| -> Pos2 {
        let home = (bseed as usize) % landing.len();
        let route = nearby_blossoms(&landing, home);
        const DWELL: f32 = 2.2; // seconds settled on one blossom
        const GLIDE: f32 = 0.6; // seconds drifting to the next
        let step = DWELL + GLIDE;
        let cycle = step * route.len() as f32;
        let phase = (bseed % 997) as f32 / 997.0 * cycle; // stagger the cluster
        let t = (time + phase).rem_euclid(cycle);
        let seg = (t / step).floor() as usize % route.len();
        let into = t - seg as f32 * step;
        let cur = landing[route[seg]];
        let base = if into < DWELL {
            cur
        } else {
            let nxt = landing[route[(seg + 1) % route.len()]];
            cur + (nxt - cur) * ((into - DWELL) / GLIDE)
        };
        let ph = (bseed & 0xffff) as f32 * 0.11;
        base + vec2((time * 3.1 + ph).sin() * 4.5, (time * 2.4 + ph * 1.7).cos() * 3.0)
    };
    // A point off the top of the frame where a bee enters or leaves.
    let sky_pt = |bseed: u64| -> Pos2 {
        let x = rect.left() + (bseed % rect.width().max(1.0) as u64) as f32;
        pos2(x, rect.top() - 8.0)
    };

    // Residents working the patch, each simulated forager standing in for a
    // little knot of bees (see [`BEE_CROWD`]).
    for &bseed in resting.iter().take(90) {
        for seed in crowd(bseed) {
            draw_bee(painter, rest_anchor(seed), time, seed);
        }
    }
    // Foragers gliding down onto the blossom they'll work; `s` already advances
    // smoothly between sim ticks (the caller folds in the renderer's sub-tick).
    // The crowd fans out across the sky, each bee dropping in on its own
    // blossom in its own time, so a returning group reads as a straggling
    // flurry rather than a wing-to-wing formation.
    for &(s, bseed) in arriving.iter().take(24) {
        for seed in crowd(bseed) {
            let a = sky_pt(seed);
            let b = rest_anchor(seed);
            let t = stagger(s, seed);
            draw_bee(painter, a + (b - a) * t, time, seed);
        }
    }
    // Foragers lifting off and climbing out of the scene — homebound or hopping
    // to the next patch. Staggered the same way, so the knot breaks up: one bee
    // is away while another is still working its flower.
    for &(s, bseed) in departing.iter().take(24) {
        for seed in crowd(bseed) {
            let a = rest_anchor(seed);
            let b = sky_pt(seed ^ 0x5151_5151);
            let t = stagger(s, seed);
            draw_bee(painter, a + (b - a) * t, time, seed);
        }
    }
}

/// How much of a flight each bee of a crowd spends waiting its turn, as a
/// fraction of the whole trip. The simulation moves the group as one, so
/// without this every bee in the knot would leave and land on exactly the same
/// frame — a rigid formation that reads as one big bee rather than a flurry.
const CROWD_STAGGER: f32 = 0.55;

/// One crowd member's own progress along a flight the simulation gives as a
/// single `s` in `0..1`.
///
/// Each bee is dealt a fixed slot in the window: the keenest sets off straight
/// away and is settled by two-thirds of the way through, the last dawdles and
/// only arrives right at the end. Clamping is what sells it — before its turn a
/// bee is still parked off-frame in the sky, and once down it is left on its
/// blossom (where `rest_anchor` keeps it busy) while its sisters trickle in.
fn stagger(s: f32, seed: u64) -> f32 {
    let lead = hash01((seed >> 13) as u32) * CROWD_STAGGER;
    (s * (1.0 + CROWD_STAGGER) - lead).clamp(0.0, 1.0)
}

/// How many bees are drawn per simulated forager.
///
/// A tile's forage is worked by far more bees than the simulation tracks
/// individually — a real patch in full bloom hums. Each simulated forager is
/// therefore shown as a small knot of bees that work the same patch together:
/// purely cosmetic, and it costs nothing in the simulation, but the scene reads
/// as a busy field of flowers instead of a handful of dots.
const BEE_CROWD: u64 = 5;

/// The identity seeds of the little group standing in for one simulated bee.
/// Every member is derived from the original seed, so the crowd is stable frame
/// to frame while each bee picks its own blossom, phase and wing flicker.
fn crowd(bseed: u64) -> impl Iterator<Item = u64> {
    (0..BEE_CROWD).map(move |k| {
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

/// A single bee: a little striped body with a flickering wing.
fn draw_bee(painter: &Painter, p: Pos2, time: f32, bseed: u64) {
    let body = Color32::from_rgb(24, 18, 8);
    let stripe = Color32::from_rgb(250, 210, 70);
    let wing = Color32::from_rgba_unmultiplied(230, 240, 255, 150);
    let ph = (bseed & 0xff) as f32;
    let flick = ((time * 22.0 + ph).sin() * 1.6).abs() + 1.4;
    painter.circle_filled(pos2(p.x, p.y - 2.0), flick, wing);
    painter.circle_filled(p, 3.0, body);
    painter.circle_filled(p, 1.9, stripe);
}

/// A resting bee's little foraging round: its home blossom plus the two nearest
/// others, so it wanders a tight cluster rather than zipping across the scene.
/// Falls back to just the home blossom when the patch is too sparse.
fn nearby_blossoms(landing: &[Pos2], home: usize) -> Vec<usize> {
    let mut route = vec![home];
    if landing.len() <= 1 {
        return route;
    }
    let h = landing[home];
    let mut others: Vec<usize> = (0..landing.len()).filter(|&i| i != home).collect();
    others.sort_by(|&a, &b| {
        let da = (landing[a] - h).length_sq();
        let db = (landing[b] - h).length_sq();
        da.total_cmp(&db)
    });
    route.extend(others.into_iter().take(2));
    route
}
