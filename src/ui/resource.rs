use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::widgets::Block;

use crate::app::App;
use crate::sim::flora::GrowthForm;
use crate::sim::flora::Species;
use crate::sim::world::FlowerPatch;
use crate::sim::{Season, Terrain};

use super::theme::{BEE, night_shade};

const BEE_GLYPH: char = '\u{25cf}'; // ●

fn set(buf: &mut Buffer, x: u16, y: u16, ch: char, fg: Color, bg: Color) {
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_char(ch);
        cell.set_fg(fg);
        cell.set_bg(bg);
    }
}

/// Draw a glyph over whatever is already in the cell, keeping the existing
/// background. Used for bees so a bee flitting across foliage or sky doesn't
/// punch a black hole in the scene behind it.
fn dot(buf: &mut Buffer, x: u16, y: u16, ch: char, fg: Color) {
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_char(ch);
        cell.set_fg(fg);
    }
}

/// A relaxing side-on portrait of the selected resource tile: a flowering tree
/// or a meadow, with the colony's bees shown sitting on the blossoms they are
/// currently working and a few more flying in.
pub fn draw(frame: &mut Frame, area: Rect, app: &App) {
    let (tx, ty) = app.resource_tile.unwrap_or(app.cursor);
    let tile = app.world.get(tx, ty).cloned();
    let here = app.current_hive().bees_on_tile((tx, ty));
    let resting = app.current_hive().bees_resting((tx, ty));
    let incoming = app.current_hive().bees_incoming((tx, ty));
    let arriving = app
        .current_hive()
        .bees_arriving((tx, ty), app.clock.tick as f64);
    let departing = app
        .current_hive()
        .bees_departing((tx, ty), app.clock.tick as f64);
    let terrain_name = tile.as_ref().map(|t| t.terrain.name()).unwrap_or("?");
    // Name the crop in bloom here, so the resource view reads as a real place
    // (a field of apple blossom, a leatherwood stand, and so on).
    let patch = app.world.flowers(tx, ty).copied();
    let flora_name = patch.map(|f| f.species.name());
    let title = match flora_name {
        Some(name) => format!(
            " Resource \u{2500} {} ({},{})  \u{00b7}  {}  \u{00b7}  {} here  \u{00b7}  {} incoming ",
            terrain_name,
            tx,
            ty,
            name,
            crate::units::bees(here as f32),
            crate::units::bees(incoming as f32)
        ),
        None => format!(
            " Resource \u{2500} {} ({},{})  \u{00b7}  {} here  \u{00b7}  {} incoming ",
            terrain_name,
            tx,
            ty,
            crate::units::bees(here as f32),
            crate::units::bees(incoming as f32)
        ),
    };
    let block = Block::bordered().title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.width < 6 || inner.height < 6 {
        return;
    }

    let tile = match tile {
        Some(t) if app.world.explored(tx, ty) => t,
        _ => return,
    };
    let light = app.clock.light();
    let season = app.clock.season();
    let tick = app.clock.tick;
    let buf = frame.buffer_mut();

    // A stable per-tile seed so the scene doesn't shimmer between frames.
    let seed = ((tx as i64) << 24 ^ (ty as i64) ^ 0x5eed_1234).unsigned_abs();

    draw_sky_and_ground(buf, inner, light);

    // Choose the scene from the plant growing here: a flowering tree, a
    // bramble bush, cultivated crop rows, or an open meadow. With no known
    // patch we fall back to the terrain (forest tiles get a tree).
    let flowers = patch.as_ref();
    match flowers.map(|f| f.species.form()) {
        Some(GrowthForm::Tree) => draw_tree(
            buf, inner, flowers, season, &resting, &arriving, &departing, seed, tick, light,
        ),
        Some(GrowthForm::Bush) => draw_bush(
            buf, inner, flowers, season, &resting, &arriving, &departing, seed, tick, light,
        ),
        Some(GrowthForm::Rows) => draw_rows(
            buf, inner, flowers, season, &resting, &arriving, &departing, seed, tick, light,
        ),
        // The terminal view has no cottage: it is a character grid, and a
        // garden's beds are the part of it that carries over. Recorded in the
        // report rather than fixed here — a drawn cottage in ASCII is its own
        // piece of work.
        Some(GrowthForm::Meadow | GrowthForm::Garden) => draw_meadow(
            buf, inner, flowers, season, &resting, &arriving, &departing, seed, tick, light,
        ),
        None => match tile.terrain {
            Terrain::Forest => draw_tree(
                buf, inner, flowers, season, &resting, &arriving, &departing, seed, tick, light,
            ),
            _ => draw_meadow(
                buf, inner, flowers, season, &resting, &arriving, &departing, seed, tick, light,
            ),
        },
    }

    super::weather::draw(buf, inner, app.weather().sky, light);
}

fn ground_top(inner: Rect) -> u16 {
    inner.y + inner.height.saturating_sub(2)
}

fn draw_sky_and_ground(buf: &mut Buffer, inner: Rect, light: f32) {
    let gtop = ground_top(inner);
    for y in inner.y..inner.y + inner.height {
        for x in inner.x..inner.x + inner.width {
            let color = if y >= gtop {
                // Grass on top of the soil.
                if y == gtop {
                    (70, 120, 50)
                } else {
                    (86, 66, 42)
                }
            } else {
                // Vertical sky gradient: paler toward the horizon.
                let f = (y - inner.y) as f32 / (gtop.saturating_sub(inner.y).max(1)) as f32;
                let top = (120.0, 170.0, 230.0);
                let hor = (200.0, 222.0, 240.0);
                let mix = |a: f32, b: f32| (a + (b - a) * f) as u8;
                (mix(top.0, hor.0), mix(top.1, hor.1), mix(top.2, hor.2))
            };
            let (r, g, b) = color;
            set(
                buf,
                x,
                y,
                ' ',
                Color::Reset,
                night_shade(Color::Rgb(r, g, b), light),
            );
        }
    }
}

fn flower_color(f: &FlowerPatch, light: f32) -> Color {
    night_shade(Color::Rgb(f.color.0, f.color.1, f.color.2), light)
}

/// Linearly blend two RGB triples (`t` = 0 keeps `a`, 1 keeps `b`).
fn mix(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}

/// The two leaf shades a tree wears this season, or `None` in winter when the
/// tree is bare. An optional species `tint` is blended in so a wattle canopy
/// reads golden, a blue gum blue-grey, a leatherwood dark rainforest green.
fn tree_foliage(season: Season, light: f32, tint: Option<(u8, u8, u8)>) -> Option<(Color, Color)> {
    let shades = match season {
        Season::Spring => Some(((96, 176, 72), (64, 138, 54))),
        Season::Summer => Some(((76, 140, 60), (54, 110, 46))),
        Season::Autumn => Some(((198, 120, 42), (150, 82, 32))),
        Season::Winter => None,
    };
    shades.map(|(a, b)| {
        let (a, b) = match tint {
            Some(t) => (mix(a, t, 0.35), mix(b, t, 0.35)),
            None => (a, b),
        };
        (
            night_shade(Color::Rgb(a.0, a.1, a.2), light),
            night_shade(Color::Rgb(b.0, b.1, b.2), light),
        )
    })
}

/// Colour of the grass/leaves on the ground this season.
fn grass_shade(season: Season, light: f32) -> Color {
    let (r, g, b) = match season {
        Season::Spring => (90, 168, 68),
        Season::Summer => (72, 140, 56),
        Season::Autumn => (156, 132, 62),
        Season::Winter => (126, 126, 102),
    };
    night_shade(Color::Rgb(r, g, b), light)
}

/// How lush the meadow grass is (coverage, height factor) this season.
fn grass_lushness(season: Season) -> (f32, f32) {
    match season {
        Season::Spring => (0.70, 1.0),
        Season::Summer => (0.62, 0.95),
        Season::Autumn => (0.48, 0.75),
        Season::Winter => (0.26, 0.5),
    }
}

/// Draw a straight branch/twig line from `(x0,y0)` to `(x1,y1)`.
fn draw_line(buf: &mut Buffer, x0: i32, y0: i32, x1: i32, y1: i32, color: Color) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = (x0, y0);
    loop {
        let glyph = if x == x0 && y == y0 {
            '\u{2502}'
        } else if sx == sy {
            '\u{2572}' // ╲
        } else {
            '\u{2571}' // ╱
        };
        if x >= 0 && y >= 0 {
            set(buf, x as u16, y as u16, glyph, color, Color::Reset);
        }
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

/// Per-species tree silhouette for the forage view, so each tree reads as
/// itself: a tall white-flowered leatherwood, a low bushy gold-smothered wattle,
/// a tall lightly-flecked blue gum, a rounded blossom-heavy orchard tree.
struct TreeProfile {
    /// Canopy centre height as a fraction of the frame (smaller = taller trunk).
    cy_frac: f32,
    /// Canopy radii as fractions of frame width/height.
    rx_frac: f32,
    ry_frac: f32,
    /// Share of canopy cells that carry a blossom (0..1).
    blossom: f32,
}

fn tree_profile(sp: Option<Species>) -> TreeProfile {
    match sp {
        // Tall, full, densely creamy-white.
        Some(Species::Leatherwood) => TreeProfile {
            cy_frac: 0.32,
            rx_frac: 0.34,
            ry_frac: 0.35,
            blossom: 0.55,
        },
        // Tall and open; only lightly flecked with blossom.
        Some(Species::BlueGum) => TreeProfile {
            cy_frac: 0.30,
            rx_frac: 0.33,
            ry_frac: 0.33,
            blossom: 0.16,
        },
        // Low, wide and bushy, smothered in golden bloom.
        Some(Species::Wattle) => TreeProfile {
            cy_frac: 0.47,
            rx_frac: 0.47,
            ry_frac: 0.34,
            blossom: 0.62,
        },
        // The other eucalypts carry like blue gum: tall, open, lightly
        // flecked. Stringybark is the shaggiest of them.
        Some(Species::WhiteGum) | Some(Species::BlackGum) => TreeProfile {
            cy_frac: 0.30,
            rx_frac: 0.32,
            ry_frac: 0.33,
            blossom: 0.18,
        },
        Some(Species::Stringybark) => TreeProfile {
            cy_frac: 0.28,
            rx_frac: 0.35,
            ry_frac: 0.36,
            blossom: 0.14,
        },
        // Banksia: low, dense and stiff, studded with its candles.
        Some(Species::Banksia) => TreeProfile {
            cy_frac: 0.46,
            rx_frac: 0.38,
            ry_frac: 0.32,
            blossom: 0.40,
        },
        // Rounded orchard tree heavy with spring blossom.
        Some(Species::AppleBlossom) | Some(Species::CherryBlossom) => TreeProfile {
            cy_frac: 0.42,
            rx_frac: 0.40,
            ry_frac: 0.30,
            blossom: 0.5,
        },
        _ => TreeProfile {
            cy_frac: 0.38,
            rx_frac: 0.40,
            ry_frac: 0.30,
            blossom: 0.28,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tree(
    buf: &mut Buffer,
    inner: Rect,
    flowers: Option<&FlowerPatch>,
    season: Season,
    resting: &[u64],
    arriving: &[(f32, u64)],
    departing: &[(f32, u64)],
    seed: u64,
    tick: u64,
    light: f32,
) {
    let mut rng = StdRng::seed_from_u64(seed);
    let gtop = ground_top(inner);
    let trunk_color = night_shade(Color::Rgb(110, 80, 45), light);
    let branch_color = night_shade(Color::Rgb(96, 68, 40), light);

    let cx = inner.x + inner.width / 2;
    let trunk_w: u16 = if inner.width >= 20 { 2 } else { 1 };

    let species = flowers.map(|f| f.species);
    let prof = tree_profile(species);
    let tint = species.and_then(|s| s.canopy_tint());
    match tree_foliage(season, light, tint) {
        // Leafy seasons: trunk into a filled canopy, sprinkled with blossoms.
        Some((foliage, foliage_dark)) => {
            let canopy_cy = inner.y as f32 + inner.height as f32 * prof.cy_frac;
            let trunk_top = canopy_cy as u16;
            for tx in 0..trunk_w {
                let x = cx.saturating_sub(trunk_w / 2) + tx;
                for y in trunk_top..gtop {
                    set(buf, x, y, '\u{2588}', trunk_color, Color::Reset);
                }
            }

            let cxf = cx as f32;
            let rx = (inner.width as f32) * prof.rx_frac;
            let ry = (inner.height as f32) * prof.ry_frac;
            let mut blossoms: Vec<(u16, u16)> = Vec::new();
            let mut foliage_cells: Vec<(u16, u16)> = Vec::new();
            for y in inner.y..gtop {
                for x in inner.x..inner.x + inner.width {
                    let dx = (x as f32 - cxf) / rx.max(1.0);
                    let dy = (y as f32 - canopy_cy) / ry.max(1.0);
                    if dx * dx + dy * dy <= 1.0 {
                        let leaf = if rng.random::<f32>() < 0.5 {
                            foliage
                        } else {
                            foliage_dark
                        };
                        set(buf, x, y, ' ', Color::Reset, leaf);
                        foliage_cells.push((x, y));
                        if let Some(f) = flowers {
                            // Scene blossom coverage is species-led (a wattle is
                            // smothered in gold, a blue gum only lightly flecked)
                            // rather than tied to the tile's forage density.
                            if rng.random::<f32>() < prof.blossom {
                                set(buf, x, y, f.species.glyph(), flower_color(f, light), leaf);
                                blossoms.push((x, y));
                            }
                        }
                    }
                }
            }
            place_bees(
                buf,
                inner,
                resting,
                &blossoms,
                &foliage_cells,
                arriving,
                departing,
                tick,
                light,
            );
        }
        // Winter: a bare tree — taller trunk with a few forking branches.
        None => {
            let fork_y = inner.y as f32 + inner.height as f32 * 0.52;
            let trunk_top = fork_y as u16;
            for tx in 0..trunk_w {
                let x = cx.saturating_sub(trunk_w / 2) + tx;
                for y in trunk_top..gtop {
                    set(buf, x, y, '\u{2588}', trunk_color, Color::Reset);
                }
            }
            let w = inner.width as f32;
            let h = inner.height as f32;
            let ends = [
                (-0.30, -0.28),
                (0.28, -0.30),
                (-0.17, -0.42),
                (0.16, -0.44),
                (0.0, -0.48),
            ];
            for (fx, fy) in ends {
                let ex = (cx as f32 + w * fx).round() as i32;
                let ey = (fork_y + h * fy).round().max(inner.y as f32) as i32;
                draw_line(buf, cx as i32, trunk_top as i32, ex, ey, branch_color);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_meadow(
    buf: &mut Buffer,
    inner: Rect,
    flowers: Option<&FlowerPatch>,
    season: Season,
    resting: &[u64],
    arriving: &[(f32, u64)],
    departing: &[(f32, u64)],
    seed: u64,
    tick: u64,
    light: f32,
) {
    let mut rng = StdRng::seed_from_u64(seed);
    let gtop = ground_top(inner);
    let stem_color = grass_shade(season, light);
    let (cover, tall) = grass_lushness(season);

    // A field of grass tufts of varying height rising from the ground; where
    // the tile is flowering, some tufts are topped with a blossom.
    let sky_top = inner.y + 1;
    let span = gtop.saturating_sub(sky_top).max(1);
    let max_h = ((span as f32) * 0.6 * tall).round() as u16;
    let max_h = max_h.clamp(1, span);
    let mut blossoms: Vec<(u16, u16)> = Vec::new();
    let mut tuft_tops: Vec<(u16, u16)> = Vec::new();
    for x in inner.x..inner.x + inner.width {
        if rng.random::<f32>() > cover {
            continue;
        }
        let h = rng.random_range(1..=max_h);
        let top = gtop.saturating_sub(h);
        for y in (top + 1)..gtop {
            set(buf, x, y, '\u{2502}', stem_color, Color::Reset);
        }
        // Blossom on top only if this tile has flowers (density-weighted).
        let blooming = flowers
            .map(|f| rng.random::<f32>() < f.density)
            .unwrap_or(false);
        if let (true, Some(f)) = (blooming, flowers) {
            set(
                buf,
                x,
                top,
                f.species.glyph(),
                flower_color(f, light),
                Color::Reset,
            );
            blossoms.push((x, top));
        } else {
            set(buf, x, top, '\u{2502}', stem_color, Color::Reset);
        }
        tuft_tops.push((x, top));
    }

    place_bees(
        buf, inner, resting, &blossoms, &tuft_tops, arriving, departing, tick, light,
    );
}

/// A blackberry bramble: a tangle of thorny canes arching up out of the ground
/// and flopping back over, strung with leaves, pale blossom and dark berries —
/// a spiky thicket rather than a tidy mound.
#[allow(clippy::too_many_arguments)]
fn draw_bush(
    buf: &mut Buffer,
    inner: Rect,
    flowers: Option<&FlowerPatch>,
    _season: Season,
    resting: &[u64],
    arriving: &[(f32, u64)],
    departing: &[(f32, u64)],
    seed: u64,
    tick: u64,
    light: f32,
) {
    let mut rng = StdRng::seed_from_u64(seed);
    let gtop = ground_top(inner);
    let cane = night_shade(Color::Rgb(96, 74, 58), light); // woody, thorny
    let leaf_a = night_shade(Color::Rgb(52, 96, 46), light);
    let leaf_b = night_shade(Color::Rgb(72, 116, 56), light);
    let berry = night_shade(Color::Rgb(40, 24, 52), light); // near-black ripe fruit

    let base_y = gtop.saturating_sub(1) as i32;
    let sky_top = inner.y as i32 + 1;
    let max_arch = (base_y - sky_top).max(2);
    let cxf = inner.x as f32 + inner.width as f32 / 2.0;

    let mut blossoms: Vec<(u16, u16)> = Vec::new();
    let mut leaf_cells: Vec<(u16, u16)> = Vec::new();
    let mut place = |buf: &mut Buffer, x: i32, y: i32, ch: char, fg: Color, is_blossom: bool| {
        if x < inner.x as i32 || x >= (inner.x + inner.width) as i32 {
            return;
        }
        if y < inner.y as i32 || y > base_y {
            return;
        }
        set(buf, x as u16, y as u16, ch, fg, Color::Reset);
        if is_blossom {
            blossoms.push((x as u16, y as u16));
        } else {
            leaf_cells.push((x as u16, y as u16));
        }
    };

    // A spread of arching canes: each roots near the base, rises to a peak, then
    // droops back down and outward, so they overlap into a thorny tangle.
    let n_canes = (inner.width / 3).clamp(5, 14);
    for _ in 0..n_canes {
        let root_x = cxf + rng.random_range(-0.42..0.42) * inner.width as f32;
        let dir = if rng.random::<bool>() { 1.0 } else { -1.0 };
        let reach = rng.random_range(0.16..0.42) * inner.width as f32;
        let peak = rng.random_range(0.45..1.0) * max_arch as f32;
        let steps = (reach.max(peak) as i32 + 4).clamp(6, 40);
        let mut prev = (root_x.round() as i32, base_y);
        for s in 0..=steps {
            let p = s as f32 / steps as f32; // 0 root .. 1 tip
            // Rise fast, arch over, droop back to near the ground at the tip.
            let arch = (p * std::f32::consts::PI).sin(); // 0 -> 1 -> 0
            let x = (root_x + dir * reach * p).round() as i32;
            let y = (base_y as f32 - arch * peak).round() as i32;
            // Cane glyph follows the local slope for a spiky, twiggy look.
            let glyph = if y < prev.1 {
                if dir > 0.0 { '\u{2571}' } else { '\u{2572}' } // ╱ ╲ rising
            } else if y > prev.1 {
                if dir > 0.0 { '\u{2572}' } else { '\u{2571}' } // falling
            } else {
                '\u{007e}' // ~ near the crest
            };
            place(buf, x, y, glyph, cane, false);
            // Leaves either side of the cane.
            if rng.random::<f32>() < 0.6 {
                let leaf = if rng.random::<f32>() < 0.5 {
                    leaf_a
                } else {
                    leaf_b
                };
                place(
                    buf,
                    x + if dir > 0.0 { -1 } else { 1 },
                    y,
                    '\u{2740}',
                    leaf,
                    false,
                );
            }
            // Blossom or a dark berry hung on the cane.
            if let Some(f) = flowers {
                let r = rng.random::<f32>();
                if r < 0.22 {
                    place(
                        buf,
                        x,
                        y - 1,
                        f.species.glyph(),
                        flower_color(f, light),
                        true,
                    );
                } else if r < 0.30 {
                    place(buf, x, y - 1, '\u{25cf}', berry, false);
                }
            }
            prev = (x, y);
        }
    }

    if blossoms.is_empty() && leaf_cells.is_empty() {
        leaf_cells.push((cxf as u16, base_y as u16));
    }
    place_bees(
        buf,
        inner,
        resting,
        &blossoms,
        &leaf_cells,
        arriving,
        departing,
        tick,
        light,
    );
}

/// A cultivated field of a crop in neat rows (lavender, poppies, tulips): evenly
/// spaced flowering stalks — lavender standing tall in spikes, poppies and
/// tulips lower on cupped stems — with the bees working the blooms.
#[allow(clippy::too_many_arguments)]
fn draw_rows(
    buf: &mut Buffer,
    inner: Rect,
    flowers: Option<&FlowerPatch>,
    _season: Season,
    resting: &[u64],
    arriving: &[(f32, u64)],
    departing: &[(f32, u64)],
    seed: u64,
    tick: u64,
    light: f32,
) {
    let mut rng = StdRng::seed_from_u64(seed);
    let gtop = ground_top(inner);
    let stem_color = night_shade(Color::Rgb(72, 118, 52), light);
    let sky_top = inner.y + 1;
    let span = gtop.saturating_sub(sky_top).max(1);

    // Lavender stands tall in spikes; poppies and tulips sit lower.
    let tall_crop = matches!(flowers.map(|f| f.species), Some(Species::Lavender));
    let base = if tall_crop { 0.55 } else { 0.38 };
    let plant_h = ((span as f32) * base).round().max(1.0) as u16;

    let mut blossoms: Vec<(u16, u16)> = Vec::new();
    let mut tops: Vec<(u16, u16)> = Vec::new();
    // Regular rows: a flowering stalk every other column.
    let mut x = inner.x + 1;
    while x < inner.x + inner.width {
        let jitter = (rng.random::<f32>() * 2.0 - 1.0).round() as i32; // -1..=1
        let h = (plant_h as i32 + jitter).clamp(1, span as i32) as u16;
        let top = gtop.saturating_sub(h);
        for y in (top + 1)..gtop {
            set(buf, x, y, '\u{2502}', stem_color, Color::Reset);
        }
        if let Some(f) = flowers {
            set(
                buf,
                x,
                top,
                f.species.glyph(),
                flower_color(f, light),
                Color::Reset,
            );
            blossoms.push((x, top));
        } else {
            set(buf, x, top, '\u{2502}', stem_color, Color::Reset);
        }
        tops.push((x, top));
        x += 2;
    }
    place_bees(
        buf, inner, resting, &blossoms, &tops, arriving, departing, tick, light,
    );
}

/// Animate the foragers working `tile`. A single `rest_anchor(seed, tick)`
/// function decides where a given bee is at any moment: it wanders a small
/// cluster of nearby blossoms (dwelling, then gliding to the next) with a gentle
/// buzz. Resting bees are drawn straight from it; foragers flying in glide from
/// the sky down onto that exact point (`s` 0\u{2192}1); departing foragers lift off
/// the same point and climb out. Because arrival, rest, and departure share one
/// anchor, a bee lands where it will work, roams its cluster, and leaves from
/// wherever it happens to be — never snapping to a fixed "home" flower. Every
/// position is derived deterministically from the tile seed and per-bee seed, so
/// motion is smooth and stable between frames with no per-bee state.
#[allow(clippy::too_many_arguments)]
fn place_bees(
    buf: &mut Buffer,
    inner: Rect,
    resting: &[u64],
    blossoms: &[(u16, u16)],
    fallback: &[(u16, u16)],
    arriving: &[(f32, u64)],
    departing: &[(f32, u64)],
    tick: u64,
    light: f32,
) {
    let bee = night_shade(BEE, (light + 0.6).min(1.0));
    let gtop = ground_top(inner);

    // Flowers foragers land on, rest on, and lift off from; fall back to tuft
    // tops, then to a point just above the ground if nothing is blooming.
    let landing: Vec<(u16, u16)> = if !blossoms.is_empty() {
        blossoms.to_vec()
    } else if !fallback.is_empty() {
        fallback.to_vec()
    } else {
        vec![(inner.x + inner.width / 2, gtop.saturating_sub(1))]
    };
    // Where a resident bee sits at a given tick: it tends a little cluster of
    // nearby blossoms, dwelling on one a while then gliding to the next, plus a
    // gentle buzz. Arrival, rest, and departure all key off this one function,
    // so a forager glides down onto the exact blossom it will work, wanders its
    // cluster, and lifts off from wherever it happens to be — no snapping back
    // to a fixed "home" flower when it lands or heads home.
    let rest_anchor = |bseed: u64, tick: u64| -> (f32, f32) {
        let home = (bseed as usize) % landing.len();
        let route = nearby_blossoms(&landing, home);
        const DWELL: u64 = 90; // ticks sitting on one blossom
        const GLIDE: u64 = 18; // ticks drifting to the next
        let step = DWELL + GLIDE;
        let cycle = (step * route.len() as u64).max(1);
        // Stagger bees so a cluster doesn't hop in unison.
        let t = (tick + bseed % cycle) % cycle;
        let seg = (t / step) as usize % route.len();
        let into = t % step;
        let cur = landing[route[seg]];
        let (cx, cy) = (cur.0 as f32, cur.1 as f32);
        let (fx, fy) = if into < DWELL {
            (cx, cy)
        } else {
            let nxt = landing[route[(seg + 1) % route.len()]];
            let g = (into - DWELL) as f32 / GLIDE as f32;
            (cx + (nxt.0 as f32 - cx) * g, cy + (nxt.1 as f32 - cy) * g)
        };
        let phase = (bseed & 0xffff) as f32 * 0.11;
        let bx = ((tick as f32) * 0.25 + phase).sin() * 0.6;
        let by = ((tick as f32) * 0.19 + phase * 1.7).cos() * 0.4;
        (fx + bx, fy + by)
    };
    // A point up in the sky where a bee enters or leaves the frame.
    let sky_pt = |bseed: u64| -> (f32, f32) {
        let x = inner.x as f32 + (bseed % inner.width.max(1) as u64) as f32;
        (x, inner.y as f32)
    };
    let plot = |buf: &mut Buffer, x: f32, y: f32| {
        let px = (x.round() as i32).clamp(inner.x as i32, (inner.x + inner.width) as i32 - 1);
        let py = (y.round() as i32).clamp(inner.y as i32, gtop as i32 - 1);
        dot(buf, px as u16, py as u16, '\u{2022}', bee);
    };

    // Resident bees working the patch: each tends a little cluster of nearby
    // blossoms via the shared `rest_anchor`, so the scene reads as bees moving
    // from flower to flower.
    for &bseed in resting.iter().take(64) {
        let (fx, fy) = rest_anchor(bseed, tick);
        let px = (fx.round() as i32).clamp(inner.x as i32, (inner.x + inner.width) as i32 - 1);
        let py = (fy.round() as i32).clamp(inner.y as i32, gtop as i32 - 1);
        dot(buf, px as u16, py as u16, BEE_GLYPH, bee);
    }

    // Foragers gliding down from the sky onto the exact blossom they'll work.
    for &(s, bseed) in arriving.iter().take(12) {
        let (ax, ay) = sky_pt(bseed);
        let (bx, by) = rest_anchor(bseed, tick);
        plot(buf, ax + (bx - ax) * s, ay + (by - ay) * s);
    }
    // Foragers lifting off from wherever they were resting and climbing out.
    for &(s, bseed) in departing.iter().take(12) {
        let (ax, ay) = rest_anchor(bseed, tick);
        let (bx, by) = sky_pt(bseed ^ 0x5151_5151);
        plot(buf, ax + (bx - ax) * s, ay + (by - ay) * s);
    }
}

/// A resident bee's little foraging round: its home blossom plus the two
/// nearest others, so it wanders a tight cluster rather than zipping across the
/// scene. Falls back to just the home blossom when the patch is too sparse.
fn nearby_blossoms(landing: &[(u16, u16)], home: usize) -> Vec<usize> {
    let mut route = vec![home];
    if landing.len() <= 1 {
        return route;
    }
    let (hx, hy) = (landing[home].0 as i32, landing[home].1 as i32);
    let mut others: Vec<usize> = (0..landing.len()).filter(|&i| i != home).collect();
    others.sort_by_key(|&i| {
        let dx = landing[i].0 as i32 - hx;
        let dy = landing[i].1 as i32 - hy;
        dx * dx + dy * dy
    });
    route.extend(others.into_iter().take(2));
    route
}
