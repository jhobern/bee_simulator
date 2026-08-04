//! The hive interior: the selected frame's comb, drawn as a hexagonal
//! honeycomb.

use egui::{Align2, Color32, FontId, Sense, Stroke, vec2};

use crate::App;
use crate::sim::interior::{
    CELL_UNITS, CAPPED_TICKS, Cell, EGG_TICKS, FRAME_COLS, LARVA_TICKS,
};
use crate::sim::time::TICKS_PER_DAY;

use super::hex::{SQRT3, draw_hex, offset_center};
use super::overlay;
use super::palette::{BARE, cell_color};

/// Draw the currently-selected frame of the current hive as a honeycomb of
/// hexagonal cells. Fills the available space in `ui`.
pub fn draw_comb(ui: &mut egui::Ui, app: &App) {
    let hive = app.current_hive();
    let frame = &hive.frames[hive.selected_frame];
    let cols = FRAME_COLS;
    let rows = frame.rows;

    let avail = ui.available_size();
    let (resp, painter) = ui.allocate_painter(avail, Sense::hover());
    let rect = resp.rect;

    // Choose a hex size so the whole frame fits, with a small margin.
    let margin = 12.0;
    let usable_w = (rect.width() - 2.0 * margin).max(16.0);
    let usable_h = (rect.height() - 2.0 * margin).max(16.0);
    // Grid extent in "size" units: width ≈ (cols + 0.5) * √3, height ≈ 1.5*rows + 0.5.
    let size_w = usable_w / ((cols as f32 + 0.5) * SQRT3);
    let size_h = usable_h / (1.5 * rows as f32 + 0.5);
    let size = size_w.min(size_h).max(2.0);

    // Centre the grid in the available rectangle.
    let grid_w = (cols as f32 + 0.5) * SQRT3 * size;
    let grid_h = (1.5 * rows as f32 + 0.5) * size;
    let origin = egui::pos2(
        rect.left() + (rect.width() - grid_w) * 0.5,
        rect.top() + (rect.height() - grid_h) * 0.5,
    );

    // Backing panel.
    painter.rect_filled(rect, 4.0, Color32::from_rgb(40, 33, 24));

    let wax = Stroke::new((size * 0.12).max(0.6), Color32::from_rgb(96, 78, 46));
    for y in 0..rows {
        for x in 0..cols {
            let cell = frame.get(x, y);
            let c = cell_color(cell);
            let center = offset_center(origin, size, x, y);
            // Bare cells are drawn faintly so drawn comb stands out.
            let stroke = if c == BARE {
                Stroke::new((size * 0.08).max(0.4), Color32::from_rgb(70, 58, 40))
            } else {
                wax
            };
            draw_hex(&painter, center, size * 0.96, c, stroke);

            // A small dark dot marks brood (egg/larva/capped) for readability.
            if cell.is_brood() {
                let dot = match cell {
                    Cell::Egg { .. } => Color32::from_rgb(150, 150, 140),
                    Cell::Larva { .. } => Color32::from_rgb(210, 200, 150),
                    _ => Color32::from_rgb(120, 84, 48),
                };
                painter.circle_filled(center, (size * 0.28).max(1.0), dot);
            }
        }
    }

    // Title / frame indicator.
    let title = format!(
        "Frame {}/{}  ·  {} cols × {} rows",
        hive.selected_frame + 1,
        hive.frames.len(),
        cols,
        rows
    );
    painter.text(
        rect.left_top() + vec2(8.0, 6.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(14.0),
        Color32::from_rgb(235, 220, 180),
    );

    // Hovering a cell shows its contents in a panel that follows the pointer.
    if let Some(p) = resp.hover_pos() {
        let w = SQRT3 * size;
        let row = (((p.y - origin.y - size) / (1.5 * size)).round() as i32)
            .clamp(0, rows as i32 - 1) as usize;
        let col = (((p.x - origin.x - (row % 2) as f32 * (w * 0.5) - w * 0.5) / w).round() as i32)
            .clamp(0, cols as i32 - 1) as usize;
        if offset_center(origin, size, col, row).distance(p) <= size * 1.1 {
            overlay::info_box(&painter, p, rect, &cell_info(col, row, frame.get(col, row)));
        }
    }
}

/// The lines shown in the hover inspection panel for comb cell `(x, y)`.
fn cell_info(x: usize, y: usize, cell: Cell) -> Vec<String> {
    let pct = |a: f32| (a / CELL_UNITS * 100.0).clamp(0.0, 100.0);
    let line = match cell {
        Cell::Bare => "Bare wax".to_string(),
        Cell::Comb => "Drawn comb".to_string(),
        Cell::Honey(a) => format!("Honey · {:.0}% full", pct(a)),
        Cell::Nectar(a) => format!("Nectar · {:.0}% full", pct(a)),
        Cell::Pollen(a) => format!("Pollen · {:.0}% full", pct(a)),
        Cell::Egg { age } => brood_line("Egg", age, EGG_TICKS, "hatch"),
        Cell::Larva { age } => brood_line("Larva", age, LARVA_TICKS, "cap"),
        Cell::Capped { age } => brood_line("Capped brood", age, CAPPED_TICKS, "emerge"),
    };
    vec![format!("Cell ({x}, {y})"), line]
}

/// Describe a brood cell's development in human terms: how long it has been in
/// this stage (in simulated days) and how far it is toward the next stage,
/// rather than a raw tick count.
fn brood_line(label: &str, age: u32, stage_ticks: u32, next: &str) -> String {
    let days = age as f32 / TICKS_PER_DAY as f32;
    let pct = (age as f32 / stage_ticks as f32 * 100.0).clamp(0.0, 100.0);
    format!("{label} · {days:.1} days ({pct:.0}% to {next})")
}
