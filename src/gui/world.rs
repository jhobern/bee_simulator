//! The overworld: a hexagonal map of the world's tiles with fog of war,
//! apiary/hive markers and foraging bees.
//!
//! The simulation itself still works on the square tile grid (foraging,
//! distances and straight-line flight are unchanged); this view is a purely
//! cosmetic remap of those square tiles onto flat-top hexagons via
//! [`HexView`], which uses an offset ("brick-wall") layout so the map looks
//! rectangular rather than skewed.
//!
//! Everything shares one coordinate space — the simulation's continuous
//! tile-space, in which tile `(x, y)` is centred at `(x + 0.5, y + 0.5)` (see
//! `Vec2::from((i32, i32))`):
//! * fixed grid features (tiles, the cursor, apiary markers) are placed with
//!   [`HexView::tile_center`], which applies the half-hex column stagger that
//!   un-skews the map;
//! * a bee is placed with [`HexView::bee_point`], which nudges it onto the same
//!   staggered cell so it sits on its apiary or the flower it is working; a
//!   flight lerps the two endpoints' staggered points, tracing a single
//!   straight line that lands exactly on both tiles;
//! * picking floors a screen point back to its tile, matching the sim's
//!   `pos as i32` reveal.

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

use crate::App;
use crate::sim::hive::BeeState;

use super::hex::{HexView, draw_hex_flat};
use super::overlay;
use super::overview::MapOverview;
use super::palette::{BLOOM, OCEAN, lerp, shadowed, terrain_color};

/// Below this hex radius (in pixels) the outlined hexagons shrink past the point
/// of useful detail *and* there are so many on screen that drawing them one by
/// one turns choppy, so we stop drawing them individually and blit the cached
/// [`MapOverview`] raster of the whole map as a single quad instead. Set well
/// above one pixel so the expensive near-overview band is covered by the cheap
/// texture rather than a flood of sub-detail hexes.
const OVERVIEW_SIZE: f32 = 5.0;

/// At or above this hex radius the per-tile edge outline and the distinct bloom
/// dot are worth drawing; below it they are invisible clutter that only slows
/// the frame, so small hexes are drawn as plain fills (with forage shown as a
/// fill tint instead of a separate dot).
const DETAIL_SIZE: f32 = 9.0;

/// What the user did to the overworld this frame, handed back to the caller so
/// it can pan/zoom/move the cursor.
pub struct Overworld {
    /// Tile the user clicked (to move the cursor), if any.
    pub clicked_tile: Option<(i32, i32)>,
    /// Apiary marker the user clicked (to select that apiary), if any. Takes
    /// precedence over `clicked_tile`.
    pub clicked_apiary: Option<usize>,
    /// Pixels dragged this frame (for panning).
    pub drag_delta: Vec2,
    /// Pointer position while over the map (for zoom-to-cursor), if any.
    pub hover_pos: Option<Pos2>,
    /// Screen centre of the map, so the caller can do zoom maths.
    pub center: Pos2,
}

/// Draw the overworld. `cam` is the tile-space point shown at screen centre,
/// `size` is the hex radius in pixels (the zoom level) and `sub_tick` is how far
/// (0..1) the wall clock has advanced toward the next simulation tick, used to
/// interpolate flying bees so they glide smoothly between ticks even at low
/// speeds.
pub fn draw_overworld(
    ui: &mut egui::Ui,
    app: &App,
    overview: &mut MapOverview,
    cam: Vec2,
    size: f32,
    sub_tick: f32,
) -> Overworld {
    let time = ui.input(|i| i.time);
    let avail = ui.available_size();
    let (resp, painter) = ui.allocate_painter(avail, Sense::click_and_drag());
    let rect = resp.rect;
    painter.rect_filled(rect, 0.0, OCEAN);

    // The flat-top, offset hex transform for this frame; `cam` is shown centred.
    let view = HexView::new(rect.center(), cam, size);

    let world = &app.world;
    let cull = rect.expand(size * 2.0);
    // The per-tile outline only earns its keep once hexes are big enough to see
    // it; at small sizes it is invisible and doubles the shape count, so drop it.
    let edge = if size >= DETAIL_SIZE {
        Stroke::new((size * 0.05).max(0.25), Color32::from_rgb(8, 10, 14))
    } else {
        Stroke::NONE
    };

    if size < OVERVIEW_SIZE {
        // Pulled right back to frame the island: the hexes would be sub-pixel
        // specks, so blit the pre-rendered whole-map raster as one quad instead
        // of striding millions of tiles every frame. The texture is laid out in
        // plain linear tile-space (matching how bees are placed), so `[0, span]`
        // maps corner-to-corner and the tiny half-hex stagger is invisible here.
        let (tex, (span_w, span_h)) =
            overview.texture(ui.ctx(), world, app.clock.tick, app.clock.month());
        let a = view.to_screen(vec2(0.0, 0.0));
        let b = view.to_screen(vec2(span_w, span_h));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(tex, Rect::from_two_pos(a, b), uv, Color32::WHITE);
    } else {
        // Close enough to see individual cells: draw the outlined hexagons, but
        // only for tiles inside the viewport — the Tasmania map is millions of
        // tiles, so scanning the whole grid every frame would be ruinous.
        let (bx0, by0, bx1, by1) = view.visible_bounds(rect);
        let x0 = bx0.max(0);
        let y0 = by0.max(0);
        let x1 = bx1.min(world.w - 1);
        let y1 = by1.min(world.h - 1);
        let month = app.clock.month();
        for y in y0..=y1 {
            for x in x0..=x1 {
                if let Some(tile) = world.get(x, y) {
                    let base = terrain_color(tile.terrain);
                    // Only tiles whose flowers are actually in blossom this
                    // month carry the bloom cue; off-season sites read bare.
                    let bloom = tile.explored
                        && tile.flowers.as_ref().is_some_and(|f| f.in_bloom(month));
                    // Forage close up gets a distinct dot; when hexes are too
                    // small for that (and the flood of circles would blur
                    // together and stall the frame), fold the cue into the fill.
                    let mut fill = if tile.explored { base } else { shadowed(base) };
                    if bloom && size < DETAIL_SIZE {
                        fill = lerp(fill, BLOOM, 0.5);
                    }
                    let c = view.tile_center(x, y);
                    if cull.contains(c) {
                        draw_hex_flat(&painter, c, size * 0.98, fill, edge);
                        if bloom && size >= DETAIL_SIZE {
                            painter.circle_filled(c, (size * 0.18).max(1.0), BLOOM);
                        }
                    }
                }
            }
        }
    }

    // Dim the land toward night by the current daylight; drawn over the terrain
    // but under bees and markers so foragers stay legible after dark.
    overlay::day_night(&painter, rect, app.clock.light());

    // Apiary markers (the selected one highlighted) and their bees.
    for (i, ap) in app.apiaries.iter().enumerate() {
        let c = view.tile_center(ap.pos.0, ap.pos.1);
        if cull.contains(c) {
            let col = if i == app.sel_apiary {
                Color32::from_rgb(255, 214, 64)
            } else {
                Color32::from_rgb(210, 170, 60)
            };
            painter.circle_filled(c, (size * 0.42).max(2.0), col);
            painter.circle_filled(c, (size * 0.2).max(1.0), Color32::from_rgb(60, 40, 12));
        }

        for hive in &ap.hives {
            // A hive that ends up on a tile of its own (rather than sharing the
            // apiary's) gets a little woodenware glyph so it reads as a hive and
            // not a stray cluster of bees.
            if hive.pos != ap.pos {
                let hc = view.tile_center(hive.pos.0, hive.pos.1);
                if cull.contains(hc) {
                    draw_hive_marker(&painter, hc, size, i == app.sel_apiary);
                }
            }

            for bee in &hive.bees {
                // A bee sits on the staggered cell it occupies (via
                // [`HexView::bee_point`]) so a resting forager lands right on its
                // apiary marker instead of half a hex above it, and a bee working
                // a flower sits on that flower. A flying bee's exact sub-tick
                // position is reconstructed from the sim's own straight-line
                // trajectory (it moves by `from.lerp(to, progress)` each tick),
                // advanced by `sub_tick` so it glides between ticks; we lerp the
                // two endpoints in screen space so the flight is a single
                // straight line that lands exactly on both tiles.
                let bc = match bee.state {
                    BeeState::Traveling { from, to, depart, arrive, .. } => {
                        let denom = (arrive.saturating_sub(depart)).max(1) as f64;
                        let elapsed =
                            app.clock.tick.saturating_sub(depart) as f64 + sub_tick as f64;
                        let f = (elapsed / denom).clamp(0.0, 1.0) as f32;
                        let a = view.bee_point(vec2(from.x, from.y));
                        let b = view.bee_point(vec2(to.x, to.y));
                        a + (b - a) * f
                    }
                    _ => view.bee_point(vec2(bee.pos.x, bee.pos.y)),
                };
                if cull.contains(bc) {
                    painter.circle_filled(bc, (size * 0.16).max(2.0), Color32::from_rgb(20, 16, 8));
                    painter.circle_filled(bc, (size * 0.1).max(1.2), Color32::from_rgb(250, 226, 90));
                }
            }
        }
    }

    // The player's cursor.
    let cur = view.tile_center(app.cursor.0, app.cursor.1);
    if cull.contains(cur) {
        draw_hex_flat(
            &painter,
            cur,
            size * 0.98,
            Color32::TRANSPARENT,
            Stroke::new((size * 0.14).max(1.5), Color32::from_rgb(255, 255, 255)),
        );
    }

    // Weather in front of everything: rain streaks, snow or a fog veil.
    overlay::precip(&painter, rect, app.weather().sky, time);

    // HUD corner: world position of the cursor + its terrain.
    let terr = world
        .get(app.cursor.0, app.cursor.1)
        .map(|t| if t.explored { t.terrain.name() } else { "unexplored" })
        .unwrap_or("—");
    painter.text(
        rect.left_top() + vec2(8.0, 6.0),
        Align2::LEFT_TOP,
        format!("cursor ({}, {})  ·  {}", app.cursor.0, app.cursor.1, terr),
        FontId::proportional(14.0),
        Color32::from_rgb(220, 224, 235),
    );

    // Hovering a tile shows a little inspection panel that follows the pointer.
    if let Some(p) = resp.hover_pos() {
        let (hx, hy) = view.pick(p);
        overlay::info_box(&painter, p, rect, &tile_info(app, hx, hy));
    }

    // A plain click (not the tail of a drag): a marker selects that apiary,
    // otherwise it moves the cursor to that tile.
    let click_pos = (resp.clicked() && resp.drag_delta() == Vec2::ZERO)
        .then(|| resp.interact_pointer_pos())
        .flatten();
    let hit = (size * 0.5).max(8.0);
    let clicked_apiary = click_pos.and_then(|p| {
        app.apiaries
            .iter()
            .position(|ap| view.tile_center(ap.pos.0, ap.pos.1).distance(p) <= hit)
    });
    let clicked_tile = match (clicked_apiary, click_pos) {
        (None, Some(p)) => Some(view.pick(p)),
        _ => None,
    };

    Overworld {
        clicked_tile,
        clicked_apiary,
        drag_delta: resp.drag_delta(),
        hover_pos: resp.hover_pos(),
        center: rect.center(),
    }
}

/// Draws a small side-on hive glyph (a stacked box with a lid and an entrance)
/// centred on `c`, sized to the current hex `size`. Used to mark a hive that
/// sits on its own overworld tile so it reads as woodenware rather than a loose
/// cluster of bees. `selected` brightens the timber when it belongs to the
/// currently selected apiary.
fn draw_hive_marker(painter: &egui::Painter, c: Pos2, size: f32, selected: bool) {
    let w = (size * 0.7).max(5.0);
    let h = (size * 0.6).max(4.0);
    let (body, lid) = if selected {
        (Color32::from_rgb(196, 146, 82), Color32::from_rgb(150, 108, 58))
    } else {
        (Color32::from_rgb(158, 118, 68), Color32::from_rgb(120, 88, 48))
    };
    let edge = Stroke::new((size * 0.05).max(0.8), Color32::from_rgb(72, 50, 26));

    // The box body sits a touch below centre so the lid can cap it.
    let body_top = c.y - h * 0.28;
    let box_rect = Rect::from_min_max(
        pos2(c.x - w * 0.5, body_top),
        pos2(c.x + w * 0.5, c.y + h * 0.5),
    );
    painter.rect_filled(box_rect, 1.0, body);
    painter.rect_stroke(box_rect, 1.0, edge, egui::StrokeKind::Middle);

    // A slightly overhanging lid.
    let lid_rect = Rect::from_min_max(
        pos2(c.x - w * 0.58, c.y - h * 0.5),
        pos2(c.x + w * 0.58, body_top),
    );
    painter.rect_filled(lid_rect, 1.0, lid);
    painter.rect_stroke(lid_rect, 1.0, edge, egui::StrokeKind::Middle);

    // The entrance slot along the bottom.
    let ent = Rect::from_min_max(
        pos2(c.x - w * 0.22, c.y + h * 0.5 - (h * 0.14).max(1.0)),
        pos2(c.x + w * 0.22, c.y + h * 0.5),
    );
    painter.rect_filled(ent, 0.0, Color32::from_rgb(40, 28, 16));
}

/// The lines shown in the hover inspection panel for tile `(x, y)`.
fn tile_info(app: &App, x: i32, y: i32) -> Vec<String> {
    let mut out = vec![format!("Tile ({x}, {y})")];
    match app.world.get(x, y) {
        None => out.push("— off the map —".into()),
        Some(t) if !t.explored => out.push("Unexplored".into()),
        Some(t) => {
            out.push(t.terrain.name().to_string());
            if let Some(f) = &t.flowers {
                let month = app.clock.month();
                out.push(format!("{} · {:.0}% cover", f.species.name(), f.density * 100.0));
                if f.in_bloom(month) {
                    out.push(format!("Nectar {:.0}/{:.0}", f.nectar, f.max_nectar));
                    out.push(format!("Pollen {:.0}/{:.0}", f.pollen, f.max_pollen));
                } else {
                    out.push("Dormant this season".into());
                }
            } else {
                out.push("No forage here".into());
            }
            let n = super::bees_on_tile(app, (x, y));
            if n > 0 {
                out.push(format!("{n} bee(s) foraging"));
            }
        }
    }
    out
}
