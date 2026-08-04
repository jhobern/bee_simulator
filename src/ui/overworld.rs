use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use crate::app::App;
use crate::geometry::hash01;
use crate::sim::Terrain;

use super::theme::{
    braille_bit, braille_char, haze, lighten, night_shade, terrain_color, APIARY, BEE, FOG, FOLIAGE,
};

/// Number of visible tiles (partial included) for a span of `cells` at zoom `z`.
fn tiles_span(cells: u16, z: i32) -> i32 {
    ((cells as i32 + z - 1) / z).max(1)
}

/// Render the top-down overworld directly into the buffer for `area`.
///
/// Terrain provides each cell's background colour; braille dots layered on top
/// (one fg colour per cell) show foliage, flowers and bees. Bees are positioned
/// in continuous world coordinates and mapped to individual braille dots, so
/// several bees can share a cell at different dots and move sub-cell distances.
pub fn draw(buf: &mut Buffer, area: Rect, app: &App) {
    let cols = area.width as usize;
    let rows = area.height as usize;
    if cols == 0 || rows == 0 {
        return;
    }
    let z = app.zoom as i32;
    let world = &app.world;
    let (tile_x0, tile_y0) = viewport_origin(area, app);

    let n = cols * rows;
    let mut bg = vec![FOG; n];
    let mut explored = vec![false; n];
    let mut flower_bits = vec![0u8; n];
    let mut flower_col = vec![(0u8, 0u8, 0u8); n];
    let mut foliage_bits = vec![0u8; n];
    let mut bee_bits = vec![0u8; n];

    // --- terrain + static dots (foliage / flowers) ------------------------
    // The whole island's terrain is drawn so the overworld reads as a map of
    // Tasmania; unexplored ground is hazed in the composite pass below, and the
    // foliage/flower detail dots are only laid down on scouted tiles.
    for cy in 0..rows {
        for cx in 0..cols {
            let idx = cy * cols + cx;
            let tx = tile_x0 + (cx as i32) / z;
            let ty = tile_y0 + (cy as i32) / z;
            let tile = match world.get(tx, ty) {
                Some(t) => t,
                None => continue, // off the map edge: leave as fog
            };
            bg[idx] = terrain_color(tile.terrain);
            explored[idx] = tile.explored;
            if !tile.explored {
                continue; // terrain shows, but forage detail stays hidden
            }

            let lcx = (cx as i32) % z;
            let lcy = (cy as i32) % z;
            for subrow in 0..4 {
                for subcol in 0..2 {
                    let dotcol = lcx * 2 + subcol;
                    let dotrow = lcy * 4 + subrow;
                    let dindex = (dotrow * (2 * z) + dotcol) as u32;
                    let bit = braille_bit(subcol, subrow);
                    match tile.terrain {
                        Terrain::Forest => {
                            if let Some(f) = &tile.flowers {
                                if hash01(tx, ty, dindex * 3 + 1) < f.density {
                                    flower_bits[idx] |= bit;
                                    flower_col[idx] = f.color;
                                    continue;
                                }
                            }
                            if hash01(tx, ty, dindex * 3) < 0.72 {
                                foliage_bits[idx] |= bit;
                            }
                        }
                        Terrain::Meadow => {
                            if let Some(f) = &tile.flowers {
                                if hash01(tx, ty, dindex * 3 + 1) < f.density {
                                    flower_bits[idx] |= bit;
                                    flower_col[idx] = f.color;
                                    continue;
                                }
                            }
                            if hash01(tx, ty, dindex * 3) < 0.12 {
                                foliage_bits[idx] |= bit;
                            }
                        }
                        Terrain::Grass => {
                            if hash01(tx, ty, dindex * 3) < 0.10 {
                                foliage_bits[idx] |= bit;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    // --- bees -------------------------------------------------------------
    // Draw the foragers of every hive in every apiary. They all work the one
    // shared landscape, so the whole island is visibly alive and crowded yards
    // are seen competing over the same flowers.
    for apiary in &app.apiaries {
        for hive in &apiary.hives {
            for bee in &hive.bees {
                if let Some((cx, cy, bit)) =
                    world_to_cell(bee.pos.x, bee.pos.y, tile_x0, tile_y0, z, cols, rows)
                {
                    bee_bits[cy * cols + cx] |= bit;
                }
            }
        }
    }

    // The apiary yard icon is no longer drawn here: it is stamped on top in a
    // separate pass (see `draw_apiary_marker`) after the weather overlay, so a
    // passing raindrop can never flash over it.

    // --- composite into the buffer ---------------------------------------
    let light = app.clock.light();
    for cy in 0..rows {
        for cx in 0..cols {
            let idx = cy * cols + cx;
            let (mut glyph, mut fg) = (' ', Color::Reset);
            if bee_bits[idx] != 0 {
                glyph = braille_char(bee_bits[idx]);
                fg = BEE;
            } else if flower_bits[idx] != 0 {
                glyph = braille_char(flower_bits[idx]);
                let (r, g, b) = flower_col[idx];
                fg = Color::Rgb(r, g, b);
            } else if foliage_bits[idx] != 0 {
                glyph = braille_char(foliage_bits[idx]);
                fg = FOLIAGE;
            }

            // Fade the whole scene toward night by the ambient light level;
            // haze land the bees haven't scouted so explored ground reads brighter.
            fg = night_shade(fg, light);
            let tile_bg = if explored[idx] { bg[idx] } else { haze(bg[idx]) };
            let mut cell_bg = night_shade(tile_bg, light);
            // Highlight the cursor tile block (kept bright so it stays visible).
            let tx = tile_x0 + (cx as i32) / z;
            let ty = tile_y0 + (cy as i32) / z;
            if (tx, ty) == app.cursor {
                cell_bg = lighten(cell_bg, 0.35);
            }

            if let Some(cell) = buf.cell_mut((area.x + cx as u16, area.y + cy as u16)) {
                cell.set_char(glyph);
                cell.set_fg(fg);
                cell.set_bg(cell_bg);
            }
        }
    }
}

/// The top-left tile of the viewport for `area`, matching what `draw` renders.
/// Shared so overlays (the apiary marker) line up exactly with the terrain.
fn viewport_origin(area: Rect, app: &App) -> (i32, i32) {
    let z = app.zoom as i32;
    let tiles_w = tiles_span(area.width, z);
    let tiles_h = tiles_span(area.height, z);
    let tile_x0 = clamp_start(app.cursor.0 - tiles_w / 2, tiles_w, app.world.w);
    let tile_y0 = clamp_start(app.cursor.1 - tiles_h / 2, tiles_h, app.world.h);
    (tile_x0, tile_y0)
}

/// Stamp the apiary yard icon (⬢) centred in each apiary's map tile, on top of
/// everything including the weather overlay so it never flickers under rain.
/// Called after `draw` and `weather::draw` for the overworld view. The apiary
/// the cursor sits on is drawn brighter so the current selection stands out.
pub fn draw_apiary_marker(buf: &mut Buffer, area: Rect, app: &App) {
    let cols = area.width as i32;
    let rows = area.height as i32;
    if cols == 0 || rows == 0 {
        return;
    }
    let z = app.zoom as i32;
    let (tile_x0, tile_y0) = viewport_origin(area, app);
    let light = app.clock.light();
    for apiary in &app.apiaries {
        let ap = apiary.pos;
        // Centre the glyph within the tile's z×z block of cells.
        let cx = (ap.0 - tile_x0) * z + z / 2;
        let cy = (ap.1 - tile_y0) * z + z / 2;
        if cx < 0 || cy < 0 || cx >= cols || cy >= rows {
            continue;
        }
        let base = if ap == app.cursor {
            lighten(APIARY, 0.25)
        } else {
            APIARY
        };
        let fg = night_shade(base, light);
        if let Some(cell) = buf.cell_mut((area.x + cx as u16, area.y + cy as u16)) {
            cell.set_char('\u{2b22}'); // ⬢ — the apiary yard
            cell.set_fg(fg);
        }
    }
}

/// Map a continuous world position to a (cell col, cell row, braille bit) within
/// the viewport, or None if outside it.
fn world_to_cell(
    wx: f32,
    wy: f32,
    tile_x0: i32,
    tile_y0: i32,
    z: i32,
    cols: usize,
    rows: usize,
) -> Option<(usize, usize, u8)> {
    let cellx_f = (wx - tile_x0 as f32) * z as f32;
    let celly_f = (wy - tile_y0 as f32) * z as f32;
    if cellx_f < 0.0 || celly_f < 0.0 {
        return None;
    }
    let cx = cellx_f.floor() as i32;
    let cy = celly_f.floor() as i32;
    if cx < 0 || cy < 0 || cx as usize >= cols || cy as usize >= rows {
        return None;
    }
    let subcol = ((cellx_f - cellx_f.floor()) * 2.0).floor().clamp(0.0, 1.0) as i32;
    let subrow = ((celly_f - celly_f.floor()) * 4.0).floor().clamp(0.0, 3.0) as i32;
    Some((cx as usize, cy as usize, braille_bit(subcol, subrow)))
}

fn clamp_start(start: i32, span: i32, world_len: i32) -> i32 {
    if world_len <= span {
        0
    } else {
        start.clamp(0, world_len - span)
    }
}
