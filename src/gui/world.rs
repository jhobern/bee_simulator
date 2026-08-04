//! The overworld: a hexagonal map of the world's tiles with fog of war,
//! apiary/hive markers and foraging bees.
//!
//! The simulation itself still works on the square tile grid (foraging,
//! distances and straight-line flight are unchanged); this view is a purely
//! cosmetic *linear* remap of those square tiles onto hexagons.
//!
//! Everything here lives in one coordinate space — the simulation's continuous
//! tile-space — so bees, revealed tiles and the cursor all line up:
//! * tile `(x, y)` is drawn centred on its cell centre `(x + 0.5, y + 0.5)`;
//! * a bee is drawn at its continuous position in that same centre-space
//!   (`pos + 0.5`), so it flies a smooth straight line through the centres of
//!   the hexes it reveals and lands on the flower/hive hex when it stops;
//! * picking floors a screen point back to its tile, matching the sim's
//!   `pos as i32` reveal.

use egui::{Align2, Color32, FontId, Pos2, Sense, Stroke, Vec2, vec2};

use crate::App;

use super::hex::{axial_center, axial_pick, axial_vec, draw_hex};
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

    // Origin such that tile-space point `cam` lands at the screen centre.
    let origin = rect.center() - axial_vec(size, cam.x, cam.y);
    let center = |q: f32, r: f32| axial_center(origin, size, q, r);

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
            draw_hex(&painter, c, size * 0.98, fill, edge);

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
                // Draw the bee at its continuous position in tile-centre space,
                // so it flies a smooth straight line through the centres of the
                // hexes it reveals (and lands on a hex centre when it stops).
                let bc = center(bee.pos.x + 0.5, bee.pos.y + 0.5);
                if cull.contains(bc) {
                    painter.circle_filled(bc, (size * 0.14).max(0.8), Color32::from_rgb(20, 16, 8));
                    painter.circle_filled(bc, (size * 0.09).max(0.5), Color32::from_rgb(250, 226, 90));
                }
            }
        }
    }

    // The player's cursor.
    let cur = center(app.cursor.0 as f32 + 0.5, app.cursor.1 as f32 + 0.5);
    if cull.contains(cur) {
        draw_hex(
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
        .then(|| resp.interact_pointer_pos().map(|p| axial_pick(origin, size, p)))
        .flatten();

    Overworld {
        clicked_tile,
        drag_delta: resp.drag_delta(),
        hover_pos: resp.hover_pos(),
        center: rect.center(),
    }
}
