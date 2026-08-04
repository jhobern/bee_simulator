//! The overworld: a hexagonal map of the world's tiles with fog of war,
//! apiary/hive markers and foraging bees.
//!
//! The simulation itself still works on the square tile grid (foraging,
//! distances and straight-line flight are unchanged); this view is a purely
//! cosmetic remap of those square tiles onto flat-top hexagons via
//! [`HexView`], which uses an offset ("brick-wall") layout so the map looks
//! rectangular rather than skewed.
//!
//! Everything here lives in one coordinate space — the simulation's continuous
//! tile-space, in which tile `(x, y)` is centred at `(x + 0.5, y + 0.5)` (see
//! `Vec2::from((i32, i32))`). So bees, revealed tiles and the cursor all line
//! up:
//! * tile `(x, y)` is drawn centred on its cell centre `(x + 0.5, y + 0.5)`;
//! * a bee is drawn at its raw continuous position, which already lives in that
//!   same centre-space, so it flies a near-straight line through the hexes it
//!   reveals (weaving gently by up to half a hex as it crosses columns, the
//!   cost of an un-skewed map) and lands on the flower/hive hex when it stops;
//! * picking floors a screen point back to its tile, matching the sim's
//!   `pos as i32` reveal.

use egui::{Align2, Color32, FontId, Pos2, Sense, Stroke, Vec2, vec2};

use crate::App;

use super::hex::{HexView, draw_hex_flat};
use super::palette::{shadowed, terrain_color};

/// What the user did to the overworld this frame, handed back to the caller so
/// it can pan/zoom/move the cursor.
pub struct Overworld {
    /// Tile the user clicked (to move the cursor), if any.
    pub clicked_tile: Option<(i32, i32)>,
    /// Pixels dragged this frame (for panning).
    pub drag_delta: Vec2,
    /// Pointer position while over the map (for zoom-to-cursor), if any.
    pub hover_pos: Option<Pos2>,
    /// Screen centre of the map, so the caller can do zoom maths.
    pub center: Pos2,
}

/// Draw the overworld. `cam` is the tile-space point shown at screen centre and
/// `size` is the hex radius in pixels (the zoom level).
pub fn draw_overworld(ui: &mut egui::Ui, app: &App, cam: Vec2, size: f32) -> Overworld {
    let avail = ui.available_size();
    let (resp, painter) = ui.allocate_painter(avail, Sense::click_and_drag());
    let rect = resp.rect;
    painter.rect_filled(rect, 0.0, Color32::from_rgb(10, 12, 16));

    // The flat-top, offset hex transform for this frame; `cam` is shown centred.
    let view = HexView::new(rect.center(), cam, size);
    let center = |x: f32, y: f32| view.to_screen(vec2(x, y));

    let world = &app.world;
    let cull = rect.expand(size * 2.0);
    let edge = Stroke::new((size * 0.05).max(0.25), Color32::from_rgb(8, 10, 14));
    for y in 0..world.h {
        for x in 0..world.w {
            let Some(tile) = world.get(x, y) else { continue };
            let c = center(x as f32 + 0.5, y as f32 + 0.5);
            if !cull.contains(c) {
                continue;
            }
            let base = terrain_color(tile.terrain);
            let fill = if tile.explored { base } else { shadowed(base) };
            draw_hex_flat(&painter, c, size * 0.98, fill, edge);

            // A tiny bloom dot marks explored tiles that currently hold flowers.
            if tile.explored && tile.flowers.is_some() {
                painter.circle_filled(c, (size * 0.18).max(1.0), Color32::from_rgb(236, 96, 160));
            }
        }
    }

    // Apiary markers (the selected one highlighted) and their bees.
    for (i, ap) in app.apiaries.iter().enumerate() {
        let c = center(ap.pos.0 as f32 + 0.5, ap.pos.1 as f32 + 0.5);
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
                // The sim already centres tile (x, y) at (x + 0.5, y + 0.5)
                // (see `Vec2::from`), so a bee's raw position is already in
                // tile-centre space — draw it as-is for a smooth straight line
                // through the hexes it reveals, landing on a hex centre at rest.
                let bc = center(bee.pos.x, bee.pos.y);
                if cull.contains(bc) {
                    painter.circle_filled(bc, (size * 0.16).max(2.0), Color32::from_rgb(20, 16, 8));
                    painter.circle_filled(bc, (size * 0.1).max(1.2), Color32::from_rgb(250, 226, 90));
                }
            }
        }
    }

    // The player's cursor.
    let cur = center(app.cursor.0 as f32 + 0.5, app.cursor.1 as f32 + 0.5);
    if cull.contains(cur) {
        draw_hex_flat(
            &painter,
            cur,
            size * 0.98,
            Color32::TRANSPARENT,
            Stroke::new((size * 0.14).max(1.5), Color32::from_rgb(255, 255, 255)),
        );
    }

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

    // A plain click (not the tail of a drag) moves the cursor to that tile.
    let clicked_tile = (resp.clicked() && resp.drag_delta() == Vec2::ZERO)
        .then(|| resp.interact_pointer_pos().map(|p| view.pick(p)))
        .flatten();

    Overworld {
        clicked_tile,
        drag_delta: resp.drag_delta(),
        hover_pos: resp.hover_pos(),
        center: rect.center(),
    }
}
