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
use super::palette::{shadowed, terrain_color};

/// Below this hex radius (in pixels) the outlined hexagons shrink past the point
/// of visible detail, so we stop drawing them one-by-one and blit the cached
/// [`MapOverview`] raster of the whole map as a single quad instead.
const OVERVIEW_SIZE: f32 = 2.0;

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
    painter.rect_filled(rect, 0.0, Color32::from_rgb(10, 12, 16));

    // The flat-top, offset hex transform for this frame; `cam` is shown centred.
    let view = HexView::new(rect.center(), cam, size);

    let world = &app.world;
    let cull = rect.expand(size * 2.0);
    let edge = Stroke::new((size * 0.05).max(0.25), Color32::from_rgb(8, 10, 14));

    if size < OVERVIEW_SIZE {
        // Pulled right back to frame the island: the hexes would be sub-pixel
        // specks, so blit the pre-rendered whole-map raster as one quad instead
        // of striding millions of tiles every frame. The texture is laid out in
        // plain linear tile-space (matching how bees are placed), so `[0, span]`
        // maps corner-to-corner and the tiny half-hex stagger is invisible here.
        let (tex, (span_w, span_h)) = overview.texture(ui.ctx(), world, app.clock.tick);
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
        for y in y0..=y1 {
            for x in x0..=x1 {
                if let Some(tile) = world.get(x, y) {
                    let base = terrain_color(tile.terrain);
                    let fill = if tile.explored { base } else { shadowed(base) };
                    let c = view.tile_center(x, y);
                    if cull.contains(c) {
                        draw_hex_flat(&painter, c, size * 0.98, fill, edge);
                        // A tiny bloom dot marks explored tiles holding flowers.
                        if tile.explored && tile.flowers.is_some() {
                            painter.circle_filled(
                                c,
                                (size * 0.18).max(1.0),
                                Color32::from_rgb(236, 96, 160),
                            );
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

/// The lines shown in the hover inspection panel for tile `(x, y)`.
fn tile_info(app: &App, x: i32, y: i32) -> Vec<String> {
    let mut out = vec![format!("Tile ({x}, {y})")];
    match app.world.get(x, y) {
        None => out.push("— off the map —".into()),
        Some(t) if !t.explored => out.push("Unexplored".into()),
        Some(t) => {
            out.push(t.terrain.name().to_string());
            if let Some(f) = &t.flowers {
                out.push(format!("{} · {:.0}% cover", f.species.name(), f.density * 100.0));
                out.push(format!("Nectar {:.0}/{:.0}", f.nectar, f.max_nectar));
                out.push(format!("Pollen {:.0}/{:.0}", f.pollen, f.max_pollen));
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
