use ratatui::style::Color;

use crate::sim::Terrain;

pub const FOG: Color = Color::Rgb(10, 10, 16);
pub const BEE: Color = Color::Rgb(245, 214, 45);
/// A waggle dancer, drawn a shade warmer/brighter than a plain worker so the
/// figure-eight recruitment dance stands out on the comb.
pub const WAGGLE: Color = Color::Rgb(255, 176, 32);
/// The overworld marker for an apiary: a warm amber honeycomb hexagon (`⬢`),
/// a shade brighter than the plain hive tone so it reads as a place to enter.
pub const APIARY: Color = Color::Rgb(233, 170, 40);
pub const FOLIAGE: Color = Color::Rgb(76, 140, 60);

pub fn terrain_rgb(terrain: Terrain) -> (u8, u8, u8) {
    match terrain {
        Terrain::Grass => (58, 104, 48),
        Terrain::Meadow => (78, 124, 52),
        Terrain::Forest => (26, 66, 32),
        Terrain::Water => (36, 82, 140),
        Terrain::Hill => (110, 96, 70),
    }
}

pub fn terrain_color(terrain: Terrain) -> Color {
    let (r, g, b) = terrain_rgb(terrain);
    Color::Rgb(r, g, b)
}

/// Mix a colour toward white by `amt` (0..=1). Used to highlight the cursor tile.
pub fn lighten(c: Color, amt: f32) -> Color {
    if let Color::Rgb(r, g, b) = c {
        let mix = |v: u8| (v as f32 + (255.0 - v as f32) * amt) as u8;
        Color::Rgb(mix(r), mix(g), mix(b))
    } else {
        c
    }
}

/// Dim a terrain colour toward the fog tint for land the bees haven't scouted
/// yet. The whole island stays visible (coastline and regions read at a glance),
/// but explored ground is left brighter so you can see where the colony has
/// actually foraged.
pub fn haze(c: Color) -> Color {
    const AMT: f32 = 0.58;
    if let (Color::Rgb(r, g, b), Color::Rgb(fr, fg, fb)) = (c, FOG) {
        let mix = |v: u8, f: u8| (v as f32 * (1.0 - AMT) + f as f32 * AMT) as u8;
        Color::Rgb(mix(r, fr), mix(g, fg), mix(b, fb))
    } else {
        c
    }
}

/// Shade a colour for the ambient light level (1.0 = full daylight,
/// 0.0 = deep night). Blends toward a dark blue night tint so the overworld
/// visibly darkens overnight and brightens through the day.
pub fn night_shade(c: Color, light: f32) -> Color {
    if let Color::Rgb(r, g, b) = c {
        // f=1.0 at noon leaves the colour untouched; f=0.25 at night keeps
        // things dim but not pitch black.
        let f = 0.25 + 0.75 * light.clamp(0.0, 1.0);
        const NIGHT: (f32, f32, f32) = (6.0, 8.0, 22.0);
        let mix = |v: u8, n: f32| ((v as f32) * f + n * (1.0 - f)) as u8;
        Color::Rgb(mix(r, NIGHT.0), mix(g, NIGHT.1), mix(b, NIGHT.2))
    } else {
        c
    }
}

/// Braille dot bit for a sub-cell position: `col` in 0..2, `row` in 0..4.
/// Unicode braille packs a 2x4 grid into one glyph, one colour per glyph.
pub fn braille_bit(col: i32, row: i32) -> u8 {
    match (col, row) {
        (0, 0) => 0x01,
        (0, 1) => 0x02,
        (0, 2) => 0x04,
        (0, 3) => 0x40,
        (1, 0) => 0x08,
        (1, 1) => 0x10,
        (1, 2) => 0x20,
        (1, 3) => 0x80,
        _ => 0,
    }
}

pub fn braille_char(bits: u8) -> char {
    char::from_u32(0x2800 + bits as u32).unwrap_or(' ')
}

// --- hive interior palette ------------------------------------------------

pub const QUEEN: Color = Color::Rgb(240, 140, 200);
/// Drones: the fat, dark males that loaf on the comb in the warm months. Drawn
/// noticeably darker and chunkier than the amber worker bees.
pub const DRONE: Color = Color::Rgb(70, 58, 44);
/// Capped, ripe honey: a warm gold cell sealed under a pale wax capping.
pub const HONEY: Color = Color::Rgb(236, 190, 70);
/// The pale wax cappings drawn over sealed honey cells.
pub const WAXCAP: Color = Color::Rgb(242, 230, 198);
/// Fresh, uncapped nectar: a deeper, glistening wet gold, distinct from the
/// pale-capped honey beside it.
pub const NECTAR: Color = Color::Rgb(206, 152, 44);
pub const POLLEN: Color = Color::Rgb(226, 142, 40);
/// Fed sugar syrup: clear and pale, so it never reads as the colony's honey.
pub const SYRUP: Color = Color::Rgb(196, 210, 214);
pub const BROOD: Color = Color::Rgb(150, 120, 80);
pub const COMB: Color = Color::Rgb(58, 46, 22);
pub const BARE: Color = Color::Rgb(20, 17, 13);

/// Glyph + foreground + background for a comb cell in the interior view.
pub fn cell_style(cell: crate::sim::interior::Cell) -> (char, Color, Color) {
    use crate::sim::interior::Cell;
    match cell {
        Cell::Bare => (' ', Color::Reset, BARE),
        Cell::Comb => (' ', Color::Reset, COMB),
        // Capped honey wears a pale wax cap (upper-half block in wax cream over
        // the gold cell), so sealed stores read differently from honey the bees
        // have ripened but not yet got round to sealing.
        // Open stores shade from empty comb toward their full colour as the
        // cell fills, so a part-full cell reads as partly stocked.
        Cell::CappedHoney(_) => ('\u{2580}', WAXCAP, fill_shade(COMB, HONEY, cell.fill_frac())),
        Cell::Honey(_) => (' ', Color::Reset, fill_shade(COMB, HONEY, cell.fill_frac())),
        Cell::Nectar(_) => (' ', Color::Reset, fill_shade(COMB, NECTAR, cell.fill_frac())),
        Cell::Pollen(_) => (' ', Color::Reset, fill_shade(COMB, POLLEN, cell.fill_frac())),
        Cell::Syrup(_) => (' ', Color::Reset, fill_shade(COMB, SYRUP, cell.fill_frac())),
        Cell::Egg { .. } => ('\u{00b7}', Color::Rgb(245, 245, 245), COMB),
        Cell::Larva { .. } => ('\u{25e6}', Color::Rgb(246, 235, 200), Color::Rgb(74, 60, 30)),
        Cell::Capped { .. } => ('\u{2229}', Color::Rgb(120, 96, 60), BROOD),
    }
}

/// Blend `from`→`to` by `t` (0..1), used to fade a store cell from empty comb
/// to its full colour by fill fraction. Non-RGB colours pass through as `to`.
pub fn fill_shade(from: Color, to: Color, t: f32) -> Color {
    // Keep even a nearly-empty cell visibly tinted so a single stored unit still
    // reads as "some stores here".
    let t = 0.35 + 0.65 * t.clamp(0.0, 1.0);
    match (from, to) {
        (Color::Rgb(fr, fg, fb), Color::Rgb(tr, tg, tb)) => {
            let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
            Color::Rgb(lerp(fr, tr), lerp(fg, tg), lerp(fb, tb))
        }
        _ => to,
    }
}

/// Natural pollen ("bee bread") colours. Real stored pollen is a patchwork of
/// hues depending on the flower it came from — bright yellow, gold, brick
/// orange, olive, cream, even dusty violet — so a pollen frame is one of the
/// most colourful things in the hive.
const POLLEN_HUES: [(u8, u8, u8); 7] = [
    (240, 210, 60),  // bright yellow
    (232, 168, 40),  // golden
    (206, 96, 44),   // brick orange
    (150, 146, 66),  // olive
    (226, 205, 150), // cream
    (156, 120, 170), // dusty violet
    (196, 132, 54),  // tan
];

/// A stable pollen colour for the cell at `(x, y)` on frame `fi`. Cells are
/// grouped coarsely so the colour comes in small same-hue patches — the way a
/// forager packs a run of neighbouring cells from one load — rather than a
/// noisy per-cell speckle. Derived purely from position, so it needs nothing
/// stored per cell and stays stable as the frame redraws.
pub fn pollen_color(fi: usize, x: usize, y: usize) -> Color {
    let gx = x / 3;
    let gy = y / 2;
    let h = fi
        .wrapping_mul(2_654_435_761)
        ^ gx.wrapping_mul(40_503)
        ^ gy.wrapping_mul(2_246_822_519);
    let (r, g, b) = POLLEN_HUES[h % POLLEN_HUES.len()];
    Color::Rgb(r, g, b)
}

/// A few representative stored-pollen hues for the cell key, spanning the range
/// (bright yellow \u{2192} brick orange \u{2192} olive \u{2192} dusty violet) so the legend can show
/// a little multi-coloured swatch — signalling that pollen is stored in many
/// colours rather than the single orange the other stores use.
pub fn pollen_legend_hues() -> [Color; 4] {
    [
        Color::Rgb(POLLEN_HUES[0].0, POLLEN_HUES[0].1, POLLEN_HUES[0].2), // bright yellow
        Color::Rgb(POLLEN_HUES[2].0, POLLEN_HUES[2].1, POLLEN_HUES[2].2), // brick orange
        Color::Rgb(POLLEN_HUES[3].0, POLLEN_HUES[3].1, POLLEN_HUES[3].2), // olive
        Color::Rgb(POLLEN_HUES[5].0, POLLEN_HUES[5].1, POLLEN_HUES[5].2), // dusty violet
    ]
}
