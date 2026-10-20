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
/// The roofline drawn over a built-up tile (`⌂`): a dark slate the pale town
/// ground can carry without the glyph disappearing into it.
pub const ROOF: Color = Color::Rgb(72, 70, 84);

pub fn terrain_rgb(terrain: Terrain) -> (u8, u8, u8) {
    match terrain {
        Terrain::Grass => (58, 104, 48),
        Terrain::Meadow => (78, 124, 52),
        Terrain::Forest => (26, 66, 32),
        Terrain::Water => (36, 82, 140),
        Terrain::Hill => (110, 96, 70),
        Terrain::Town => (126, 124, 136),
        // Buttongrass moorland: the same tawny ochre the map proper uses
        // (see `gui::terrain::ground`), a shade down for the terminal, where
        // the glyph sits on top of the ground colour rather than beside it.
        Terrain::Moor => (122, 74, 18),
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
/// The comb's own colours come from [`crate::comb_palette`], the one table
/// both front-ends paint a frame from. The terminal used to keep its own set,
/// which is how the two views drifted apart on what a frame looks like and how
/// the strips ended up with pairs of bands a colour-blind player cannot tell
/// apart — the palette module measures every pair in ΔE and the terminal gets
/// the benefit of that for nothing.
const fn rgb(c: crate::comb_palette::Rgb) -> Color {
    Color::Rgb(c.0, c.1, c.2)
}

/// Capped, ripe honey: a warm gold cell sealed under a pale wax capping.
pub const HONEY: Color = rgb(crate::comb_palette::HONEY);
/// The pale wax cappings drawn over sealed honey cells.
pub const WAXCAP: Color = rgb(crate::comb_palette::CAPPING);
/// Fresh, uncapped nectar: a dark, wet russet, distinct from the ripe gold and
/// the pale-capped honey beside it.
pub const NECTAR: Color = rgb(crate::comb_palette::NECTAR);
/// Raw stored pollen, as the key paints it: a representative colour out of the
/// species table, since a real pollen cell takes the hue of its own flower.
pub fn pollen() -> Color {
    rgb(crate::comb_palette::CellClass::Pollen.swatch())
}
/// Cured bee bread: the same pollen, darkened and dulled by the ferment and
/// the honey glaze over it, so a cured cell reads as older than the raw load
/// rammed in beside it.
pub fn bee_bread() -> Color {
    rgb(crate::comb_palette::CellClass::BeeBread.swatch())
}
/// Fed sugar syrup: clear and cool, so it never reads as the colony's honey.
pub const SYRUP: Color = rgb(crate::comb_palette::SYRUP);
/// A brood capping, tinted out of the comb it is spun from.
pub const BROOD: Color = rgb(crate::comb_palette::BROOD_CAP_LEGEND);
/// Empty drawn comb, at the stain of a frame a couple of seasons old.
pub const COMB: Color = rgb(crate::comb_palette::COMB_LEGEND);
/// Bare foundation, not yet drawn out.
pub const BARE: Color = rgb(crate::comb_palette::FOUNDATION);

/// The base a part-filled store is shaded up from.
///
/// Not the comb's own colour: a terminal cell is a block of flat colour with no
/// shape to it, so "nearly empty" has to be read off brightness alone, and
/// blending from the mid-tan of drawn comb leaves a lightly stocked cell within
/// a few ΔE of the empty one beside it. Shading up out of the dark of an unlit
/// cell mouth gives the fill the whole range to move over, and matches what the
/// graphical view does with light and depth instead.
const FILL_FLOOR: Color = Color::Rgb(58, 46, 22);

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
        Cell::CappedHoney(_) => (
            '\u{2580}',
            WAXCAP,
            fill_shade(FILL_FLOOR, HONEY, cell.fill_frac()),
        ),
        Cell::Honey(_) => (
            ' ',
            Color::Reset,
            fill_shade(FILL_FLOOR, HONEY, cell.fill_frac()),
        ),
        Cell::Nectar(_) => (
            ' ',
            Color::Reset,
            fill_shade(FILL_FLOOR, NECTAR, cell.fill_frac()),
        ),
        Cell::Pollen(_) => (
            ' ',
            Color::Reset,
            fill_shade(FILL_FLOOR, pollen(), cell.fill_frac()),
        ),
        Cell::BeeBread(_) => (
            ' ',
            Color::Reset,
            fill_shade(FILL_FLOOR, bee_bread(), cell.fill_frac()),
        ),
        Cell::Syrup(_) => (
            ' ',
            Color::Reset,
            fill_shade(FILL_FLOOR, SYRUP, cell.fill_frac()),
        ),
        Cell::Egg { .. } => ('\u{00b7}', rgb(crate::comb_palette::BROOD_WHITE), COMB),
        Cell::Larva { .. } => ('\u{25e6}', rgb(crate::comb_palette::BROOD_WHITE), COMB),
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

/// The colour of the pollen in cell `(x, y)` on frame `fi` — the flower it was
/// packed from, where that is recorded — taken from the
/// shared [`crate::pollen`] table so the graphical view paints the same frame
/// the same colours.
pub fn pollen_color(from: Option<crate::pollen::Source>, fi: usize, x: usize, y: usize) -> Color {
    let (r, g, b) = crate::pollen::hue(from, fi, x, y);
    Color::Rgb(r, g, b)
}

/// The same cell's colour once the bees have cured the pollen into bee bread.
pub fn bee_bread_color(
    from: Option<crate::pollen::Source>,
    fi: usize,
    x: usize,
    y: usize,
) -> Color {
    let (r, g, b) = crate::pollen::cured(crate::pollen::hue(from, fi, x, y));
    Color::Rgb(r, g, b)
}

/// A few representative stored-pollen hues for the cell key, drawn from real
/// flowers (wattle, wildflower, clover, poppy) so the legend can show a little
/// multi-coloured swatch — signalling that pollen is stored in as many colours
/// as there are things in bloom, rather than the single orange the other
/// stores use.
pub fn pollen_legend_hues(cured: bool) -> [Color; 4] {
    crate::pollen::LEGEND.map(|s| {
        // Through the same lightness band a stored cell goes through, so the
        // key is painted in colours the comb can actually show.
        let h = crate::pollen::band(crate::pollen::species_hue(s));
        let (r, g, b) = if cured { crate::pollen::cured(h) } else { h };
        Color::Rgb(r, g, b)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cielab::{Cvd, delta_e, delta_e_cvd};

    /// The terminal map's ground palette, held to the same bars the overworld's
    /// is held to by `gui::terrain::every_ground_reads_apart_from_every_other_ground`:
    /// ΔE₀₀ ≥ 10 for normal vision and ≥ 6 under protanopia and deuteranopia.
    ///
    /// The terminal had no such test, so nothing stopped two terrains becoming
    /// one colour there — and S12 added `Moor` to this table without anything
    /// checking it landed clear of the rest. (It did: its worst pair is Hill at
    /// 13.7 normal, 10.6 deuteranopic.)
    ///
    /// Unlike the overworld's, this palette is one flat colour per terrain —
    /// no elevation ramp and no per-tile jitter — so the whole thing is 21
    /// pairs and they are all measured.
    ///
    /// **Two pairs fail the bars today and are listed below rather than fixed.**
    /// Both predate S12 and neither is this package's to retune: the palette is
    /// the owner's to choose, and nobody here can see the screen to judge a
    /// replacement. They are pinned at the values measured on 2026-10-20 so
    /// they cannot quietly get worse while the decision is pending.
    #[test]
    fn every_terrain_reads_apart_from_every_other_terrain() {
        // (pair, normal, protan, deutan) — the floor each known-bad pair is
        // held to, a touch under what it measures, so rounding cannot trip it.
        let known: &[((Terrain, Terrain), f64, f64, f64)] = &[
            // Two greens a shade apart: 58,104,48 against 78,124,52 is the
            // same hue at the same chroma, 20 levels brighter. Worst pair in
            // the table for normal vision, and the one a player is most likely
            // to meet, grass and meadow being the island's two commonest
            // grounds. Colour-blind vision is not the problem here — it reads
            // 7.8 to everybody.
            ((Terrain::Grass, Terrain::Meadow), 7.7, 7.7, 7.7),
            // Green against warm grey: fine to normal vision at 19.9, and the
            // classic red-green collapse otherwise. 4.6 to a deuteranope is
            // the worst figure in the table under any vision.
            ((Terrain::Grass, Terrain::Hill), 19.8, 6.8, 4.5),
        ];
        let mut worst: Option<((Terrain, Terrain), f64, &str)> = None;
        for (n, &a) in Terrain::ALL.iter().enumerate() {
            for &b in &Terrain::ALL[n + 1..] {
                let (x, y) = (terrain_rgb(a), terrain_rgb(b));
                let normal = delta_e(x, y);
                let protan = delta_e_cvd(x, y, Cvd::Protanopia);
                let deutan = delta_e_cvd(x, y, Cvd::Deuteranopia);
                if let Some(&(_, kn, kp, kd)) =
                    known.iter().find(|&&(p, ..)| p == (a, b) || p == (b, a))
                {
                    assert!(
                        normal >= kn && protan >= kp && deutan >= kd,
                        "{a:?}/{b:?} has got worse: {normal:.1} / p {protan:.1} / d {deutan:.1}, \
                         was held at {kn:.1} / p {kp:.1} / d {kd:.1}"
                    );
                    continue;
                }
                for (bar, got, who) in [
                    (10.0, normal, "at a glance"),
                    (6.0, protan, "to a protanope"),
                    (6.0, deutan, "to a deuteranope"),
                ] {
                    assert!(got >= bar, "{a:?}/{b:?} is {got:.1} apart {who}");
                    if worst.is_none_or(|(_, w, _)| got - bar < w) {
                        worst = Some(((a, b), got - bar, who));
                    }
                }
            }
        }
        let (pair, margin, who) = worst.expect("the palette has more than one terrain in it");
        println!("tightest clearing pair: {pair:?} by {margin:.1} {who}");
    }
}
