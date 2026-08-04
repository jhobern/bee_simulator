//! The overworld: a hexagonal map of the world's tiles with fog of war,
//! apiary/hive markers and foraging bees.
//!
//! The simulation itself still works on the square tile grid (foraging,
//! distances and straight-line flight are unchanged); this view is a purely
//! cosmetic *linear* remap of those square tiles onto hexagons, so a bee flying
//! a straight line in tile-space still looks straight here.

use egui::{Align2, Color32, FontId, Sense, Stroke, pos2, vec2};

use crate::App;

use super::hex::{axial_center, axial_pick, draw_hex};
use super::palette::{FOG, terrain_color};

/// Draw the overworld. `size` is the hex radius in pixels (the zoom level).
/// Returns the tile the user clicked this frame, if any (for cursor moves).
pub fn draw_overworld(ui: &mut egui::Ui, app: &App, size: f32) -> Option<(i32, i32)> {
    let avail = ui.available_size();
    let (resp, painter) = ui.allocate_painter(avail, Sense::click());
    let rect = resp.rect;
    painter.rect_filled(rect, 0.0, Color32::from_rgb(16, 18, 24));

    // Centre the view on the currently-selected apiary (fall back to the hive).
    let (cx, cy) = app
        .apiaries
        .get(app.sel_apiary)
        .map(|a| a.pos)
        .unwrap_or(app.world.hive_pos);
    let focus = axial_center(pos2(0.0, 0.0), size, cx as f32, cy as f32);
    let origin = pos2(
        rect.center().x - focus.x + rect.left(),
        rect.center().y - focus.y + rect.top(),
    );

    let world = &app.world;
    let cull = rect.expand(size * 2.0);
    for y in 0..world.h {
        for x in 0..world.w {
            let Some(tile) = world.get(x, y) else { continue };
            let center = axial_center(origin, size, x as f32, y as f32);
            if !cull.contains(center) {
                continue;
            }
            let fill = if tile.explored {
                terrain_color(tile.terrain)
            } else {
                FOG
            };
            let stroke = Stroke::new((size * 0.06).max(0.3), Color32::from_rgb(12, 14, 20));
            draw_hex(&painter, center, size * 0.98, fill, stroke);

            // A tiny bloom dot marks explored tiles that currently hold flowers.
            if tile.explored && tile.flowers.is_some() {
                painter.circle_filled(center, (size * 0.18).max(1.0), Color32::from_rgb(236, 96, 160));
            }
        }
    }

    // Apiary markers (the selected one highlighted).
    for (i, ap) in app.apiaries.iter().enumerate() {
        let c = axial_center(origin, size, ap.pos.0 as f32, ap.pos.1 as f32);
        if !cull.contains(c) {
            continue;
        }
        let selected = i == app.sel_apiary;
        let col = if selected {
            Color32::from_rgb(255, 214, 64)
        } else {
            Color32::from_rgb(210, 170, 60)
        };
        painter.circle_filled(c, (size * 0.42).max(2.0), col);
        painter.circle_filled(c, (size * 0.2).max(1.0), Color32::from_rgb(60, 40, 12));

        // Foraging bees belonging to this apiary's hives.
        for hive in &ap.hives {
            for bee in &hive.bees {
                let bc = axial_center(origin, size, bee.pos.x, bee.pos.y);
                if cull.contains(bc) {
                    painter.circle_filled(bc, (size * 0.12).max(0.8), Color32::from_rgb(20, 16, 8));
                    painter.circle_filled(bc, (size * 0.08).max(0.5), Color32::from_rgb(250, 226, 90));
                }
            }
        }
    }

    // The player's cursor.
    let cur = axial_center(origin, size, app.cursor.0 as f32, app.cursor.1 as f32);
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

    // Mouse picking: a click moves the cursor to that tile.
    if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        return Some(axial_pick(origin, size, p));
    }
    None
}
