use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use crate::app::App;
use crate::geometry::{Vec2, hash01};
use crate::sim::hex;
use crate::sim::{Terrain, Tile, World};

use super::theme::{
    APIARY, BEE, FOG, FOLIAGE, ROOF, braille_bit, braille_char, haze, lighten, night_shade,
    terrain_color,
};

/// The overworld zoom ladder, in world units per character cell *across*, from
/// most zoomed-out (index 0) to most zoomed-in.
///
/// The world is hexagonal (see [`crate::sim::hex`]); the terminal is not. So
/// rather than owning the grid the way the graphical map does, this view
/// rasterises: every character cell is a little rectangle of world space, and
/// whichever hex covers its centre is what the cell paints. Zooming is then
/// just a matter of how much world one cell swallows — no separate
/// downsample/upsample cases, and no assumption that a tile is a square.
const ZOOM_LADDER: &[f32] = &[48.0, 24.0, 12.0, 6.0, 3.0, 1.5, 0.75, 0.5, 0.25];

/// A character cell is about twice as tall as it is wide, so it must cover
/// twice as much world vertically as horizontally for the island to keep its
/// true shape instead of being stretched up the screen.
const CELL_ASPECT: f32 = 2.0;

/// Highest valid zoom index (most zoomed in). Kept in step with [`ZOOM_LADDER`].
pub const ZOOM_MAX: u16 = 8;

/// World units one character cell covers, `(across, down)`.
fn cell_units(zoom: u16) -> (f32, f32) {
    let ux = ZOOM_LADDER[(zoom as usize).min(ZOOM_LADDER.len() - 1)];
    (ux, ux * CELL_ASPECT)
}

/// How many hex columns/rows the overworld cursor advances per keypress at this
/// zoom: enough to visibly leave the cell it was in when zoomed out, and a
/// single hex once cells are smaller than a hex.
pub fn zoom_step(zoom: u16) -> (i32, i32) {
    let (ux, uy) = cell_units(zoom);
    (
        ((ux / hex::COL_STEP).round() as i32).max(1),
        (uy.round() as i32).max(1),
    )
}

/// A short label for the status bar, e.g. `1/8`, `1`, `4` (× is added by the
/// caller). Zoomed-out levels read as fractions, zoomed-in as whole multiples.
pub fn zoom_label(zoom: u16) -> String {
    let (ux, _) = cell_units(zoom);
    if ux > 1.0 {
        format!("1/{:.0}", ux)
    } else {
        format!("{:.0}", (1.0 / ux).round())
    }
}

/// Render the top-down overworld directly into the buffer for `area`.
///
/// The world's hexes are rasterised into character cells: each cell covers a
/// little rectangle of world space and paints the hex that covers it. Terrain
/// provides the cell's background colour; braille dots layered on top (one fg
/// colour per cell) show foliage, flowers and bees, each dot resolving its own
/// hex so a cell straddling a coastline dithers between the two instead of
/// snapping to one. Bees are placed by their continuous world position, so
/// several can share a cell at different dots and move sub-cell distances.
pub fn draw(buf: &mut Buffer, area: Rect, app: &App) {
    let cols = area.width as usize;
    let rows = area.height as usize;
    if cols == 0 || rows == 0 {
        return;
    }
    let (ux, uy) = cell_units(app.zoom);
    let world = &app.world;
    let (ox, oy) = viewport_origin(area, app);

    let n = cols * rows;
    let mut bg = vec![FOG; n];
    let mut explored = vec![false; n];
    let mut flower_bits = vec![0u8; n];
    let mut flower_col = vec![(0u8, 0u8, 0u8); n];
    let mut foliage_bits = vec![0u8; n];
    let mut bee_bits = vec![0u8; n];
    let mut built_up = vec![false; n];

    // --- terrain + static dots (foliage / flowers) ------------------------
    // The whole island's terrain is drawn so the overworld reads as a map of
    // Tasmania; unexplored ground is hazed in the composite pass below, and the
    // foliage/flower detail dots are only laid down on scouted hexes.
    for cy in 0..rows {
        for cx in 0..cols {
            let idx = cy * cols + cx;
            let x0 = ox + cx as f32 * ux;
            let y0 = oy + cy as f32 * uy;
            let Some((tile, seen)) = cell_tile(world, x0, y0, ux, uy) else {
                continue; // off the map edge: leave as fog
            };
            bg[idx] = terrain_color(tile.terrain);
            explored[idx] = seen;
            built_up[idx] = tile.terrain == Terrain::Town;

            for subrow in 0..4 {
                for subcol in 0..2 {
                    let p = Vec2::new(
                        x0 + (subcol as f32 + 0.5) * ux * 0.5,
                        y0 + (subrow as f32 + 0.5) * uy * 0.25,
                    );
                    let (tx, ty) = hex::hex_at(p);
                    if world.get(tx, ty).is_none() {
                        continue;
                    }
                    if !world.explored(tx, ty) {
                        continue; // terrain shows, but forage detail stays hidden
                    }
                    // Index the dot by where it falls *within its hex*, so the
                    // speckle is anchored to the ground rather than to the
                    // screen: a hex keeps its own pattern at every zoom.
                    let dindex = dot_index(p, tx, ty);
                    let bit = braille_bit(subcol, subrow);
                    let Some(dt) = world.get(tx, ty) else {
                        continue;
                    };
                    match dt.terrain {
                        Terrain::Forest => {
                            if let Some(f) = world.flowers(tx, ty)
                                && hash01(tx, ty, dindex * 3 + 1) < f.density
                            {
                                flower_bits[idx] |= bit;
                                flower_col[idx] = f.color;
                                continue;
                            }
                            if hash01(tx, ty, dindex * 3) < 0.72 {
                                foliage_bits[idx] |= bit;
                            }
                        }
                        Terrain::Meadow => {
                            if let Some(f) = world.flowers(tx, ty)
                                && hash01(tx, ty, dindex * 3 + 1) < f.density
                            {
                                flower_bits[idx] |= bit;
                                flower_col[idx] = f.color;
                                continue;
                            }
                            if hash01(tx, ty, dindex * 3) < 0.12 {
                                foliage_bits[idx] |= bit;
                            }
                        }
                        Terrain::Grass if hash01(tx, ty, dindex * 3) < 0.10 => {
                            foliage_bits[idx] |= bit;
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
                if let Some((bx, by, bit)) = world_to_cell(bee.pos, ox, oy, ux, uy, cols, rows) {
                    bee_bits[by * cols + bx] |= bit;
                }
            }
        }
    }

    // The apiary yard icon is no longer drawn here: it is stamped on top in a
    // separate pass (see `draw_apiary_marker`) after the weather overlay, so a
    // passing raindrop can never flash over it.

    // --- composite into the buffer ---------------------------------------
    let light = app.clock.light();
    // The cell holding the cursor's hex, so the highlight lands on the cell the
    // player is actually pointing at however many hexes a cell covers.
    let cursor_cell = world_to_cell(
        hex::center(app.cursor.0, app.cursor.1),
        ox,
        oy,
        ux,
        uy,
        cols,
        rows,
    )
    .map(|(x, y, _)| (x, y));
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
            } else if built_up[idx] {
                // A roofline rather than a braille speckle: a town is the one
                // ground whose character is built, not grown, and at the zooms
                // where a cell holds many hexes the glyph is what says so.
                glyph = '\u{2302}'; // ⌂
                fg = ROOF;
            }

            // Fade the whole scene toward night by the ambient light level;
            // haze land the bees haven't scouted so explored ground reads brighter.
            fg = night_shade(fg, light);
            let tile_bg = if explored[idx] {
                bg[idx]
            } else {
                haze(bg[idx])
            };
            let mut cell_bg = night_shade(tile_bg, light);
            if cursor_cell == Some((cx, cy)) {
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

/// Where a dot falls inside its own hex, quantised to an 8×8 grid, as a stable
/// hash stream index. Anchoring the speckle to the hex (rather than to the
/// screen cell) keeps a patch of forest looking like the same patch of forest
/// as the player zooms in and out.
fn dot_index(p: Vec2, tx: i32, ty: i32) -> u32 {
    let c = hex::center(tx, ty);
    let qx = (((p.x - c.x) / hex::COL_STEP + 0.5) * 8.0).clamp(0.0, 7.0) as u32;
    let qy = ((p.y - c.y + 0.5) * 8.0).clamp(0.0, 7.0) as u32;
    qy * 8 + qx
}

/// The world-space point at the top-left corner of the viewport for `area`,
/// matching what `draw` renders. Shared so overlays (the apiary marker) line up
/// exactly with the terrain.
fn viewport_origin(area: Rect, app: &App) -> (f32, f32) {
    let (ux, uy) = cell_units(app.zoom);
    let span_w = area.width.max(1) as f32 * ux;
    let span_h = area.height.max(1) as f32 * uy;
    let c = hex::center(app.cursor.0, app.cursor.1);
    // The map's own world-space extent, plus the half cell each edge hex sticks
    // out by.
    let (world_w, world_h) = (
        (app.world.w - 1).max(0) as f32 * hex::COL_STEP + hex::COL_STEP,
        (app.world.h - 1).max(0) as f32 + 1.0,
    );
    (
        clamp_start(c.x - span_w * 0.5, span_w, world_w) - hex::COL_STEP * 0.5,
        clamp_start(c.y - span_h * 0.5, span_h, world_h) - 0.5,
    )
}

/// Stamp the apiary yard icon (⬢) centred on each apiary's hex, on top of
/// everything including the weather overlay so it never flickers under rain.
/// Called after `draw` and `weather::draw` for the overworld view. The apiary
/// the cursor sits on is drawn brighter so the current selection stands out.
pub fn draw_apiary_marker(buf: &mut Buffer, area: Rect, app: &App) {
    let cols = area.width as usize;
    let rows = area.height as usize;
    if cols == 0 || rows == 0 {
        return;
    }
    let (ux, uy) = cell_units(app.zoom);
    let (ox, oy) = viewport_origin(area, app);
    let light = app.clock.light();
    for apiary in &app.apiaries {
        let ap = apiary.pos;
        let Some((cx, cy, _)) = world_to_cell(hex::center(ap.0, ap.1), ox, oy, ux, uy, cols, rows)
        else {
            continue;
        };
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

/// Map a continuous world position to a (cell col, cell row, braille bit)
/// within the viewport, or None if outside it.
fn world_to_cell(
    p: Vec2,
    ox: f32,
    oy: f32,
    ux: f32,
    uy: f32,
    cols: usize,
    rows: usize,
) -> Option<(usize, usize, u8)> {
    let cellx_f = (p.x - ox) / ux;
    let celly_f = (p.y - oy) / uy;
    if cellx_f < 0.0 || celly_f < 0.0 {
        return None;
    }
    let (cx, cy) = (cellx_f.floor() as i32, celly_f.floor() as i32);
    if cx < 0 || cy < 0 || cx as usize >= cols || cy as usize >= rows {
        return None;
    }
    let subcol = ((cellx_f - cellx_f.floor()) * 2.0).floor().clamp(0.0, 1.0) as i32;
    let subrow = ((celly_f - celly_f.floor()) * 4.0).floor().clamp(0.0, 3.0) as i32;
    Some((cx as usize, cy as usize, braille_bit(subcol, subrow)))
}

/// The tile a screen cell paints, given the world-space rectangle `(x0, y0)` ..
/// `+ (ux, uy)` it covers.
///
/// While a cell is no bigger than a hex this is simply the hex under its
/// centre. Once a cell swallows several hexes it samples across them, preferring
/// land so the coastline and thin peninsulas survive, marking the cell explored
/// if any land hex in it was scouted.
fn cell_tile(world: &World, x0: f32, y0: f32, ux: f32, uy: f32) -> Option<(Tile, bool)> {
    let mid = Vec2::new(x0 + ux * 0.5, y0 + uy * 0.5);
    if ux <= hex::COL_STEP && uy <= 1.0 {
        let (x, y) = hex::hex_at(mid);
        return world.get(x, y).map(|t| (*t, world.explored(x, y)));
    }
    // Sampling every hex in a cell gets expensive once the island is huge and
    // you zoom right out, so take a bounded grid of samples (never more than
    // 8×8) across the cell instead.
    let nx = ((ux / hex::COL_STEP).ceil() as i32).clamp(1, 8);
    let ny = (uy.ceil() as i32).clamp(1, 8);
    let mut land: Option<Tile> = None;
    let mut water: Option<Tile> = None;
    let mut explored = false;
    for sy in 0..ny {
        for sx in 0..nx {
            let p = Vec2::new(
                x0 + (sx as f32 + 0.5) / nx as f32 * ux,
                y0 + (sy as f32 + 0.5) / ny as f32 * uy,
            );
            let (hx, hy) = hex::hex_at(p);
            match world.get(hx, hy) {
                None => {}
                Some(t) if t.terrain == Terrain::Water => {
                    if water.is_none() {
                        water = Some(*t);
                    }
                }
                Some(t) => {
                    if world.explored(hx, hy) {
                        explored = true;
                    }
                    if land.is_none() {
                        land = Some(*t);
                    }
                }
            }
        }
    }
    land.map(|t| (t, explored))
        .or_else(|| water.map(|t| (t, false)))
}

/// Clamp a viewport start so the visible window stays over the map (or is
/// centred on it when the map is smaller than the window).
fn clamp_start(start: f32, span: f32, world_len: f32) -> f32 {
    if world_len <= span {
        (world_len - span) * 0.5
    } else {
        start.clamp(0.0, world_len - span)
    }
}
