//! A cached mip pyramid of the overworld, so a zoomed-out map can show what a
//! block of country really looks like rather than a few tiles plucked out of it.
//!
//! Zooming out merges tiles: past a point each drawn hexagon stands for a
//! `lod × lod` block (see [`super::world`]). Summarising such a block by taking
//! a handful of point samples is what a GPU would do without mipmaps, and it
//! fails the same way — anything smaller than the gap between samples flickers
//! in and out as the zoom changes, so a freshly explored clearing or one of the
//! island's thread-thin rivers would appear, vanish and change shape while the
//! player simply scrolled the wheel.
//!
//! So we do what mipmapping does: pre-average the map into successively coarser
//! levels (2, 4, 8, 16 and 32 tiles to a cell), and let each coarse hexagon read
//! whichever level is closest below its own size. Every tile then contributes to
//! whatever is drawn over it, at every zoom, and features fade with distance
//! instead of blinking.
//!
//! Averaging millions of tiles is far too much to do per frame, and fog of war
//! and the seasons keep changing the answer, so the pyramid is rebuilt on a
//! timer — and then only a band at a time, spreading the work over a handful of
//! frames so the map never stalls for it.

use egui::Color32;

use super::palette::shadowed;
use crate::sim::flora::Species;
use crate::sim::time::Month;
use crate::sim::world::World;

/// Once the pyramid is this many sim ticks old, start a fresh sweep so newly
/// explored ground and depleted forage show up. Matches the whole-map raster's
/// refresh: fog spreads slowly enough that a little latency is invisible.
const REFRESH_TICKS: u64 = 120;

/// How many levels to keep, the finest holding 2×2 tiles per cell. Four levels
/// reach 16 tiles to a cell, which is as coarse as any level of detail the map
/// draws as hexes has use for (see `MAX_LOD` in [`super::world`]).
const LEVELS: usize = 4;

/// Rows of the finest level refreshed per sweep step. A step costs a fraction
/// of a millisecond per thousand rows, so the whole map is re-summarised over a
/// few frames rather than in one hitch. Kept a multiple of `2^(LEVELS-1)` so
/// each band lines up with a whole number of cells on every coarser level.
const BAND_ROWS: i32 = 128;

/// One cell of one level: the blended look of the square of tiles beneath it.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Cell {
    /// Mean terrain colour of the tiles below, each already dimmed if it is
    /// still under fog. Meaningless where `cover` is zero.
    r: u8,
    g: u8,
    b: u8,
    /// Share of the square that is actually on the map, so a cell straddling
    /// the grid's edge averages the tiles it really holds rather than being
    /// dragged toward nothing by the emptiness beside it. This is a question
    /// about the *grid*, not about the terrain: sea tiles are covered ground
    /// like any other; water's own colour already says so.
    cover: u8,
    /// The most widespread species in blossom below, if any tile the player has
    /// seen is flowering.
    bloom: Option<Species>,
    /// Mean height of the land below, 0..=255. Carried so a zoomed-out map can
    /// still be shaded for relief: the colours have already been averaged by
    /// the time a coarse cell is drawn, and a hillshade computed from averaged
    /// *colours* would shade the vegetation rather than the ground.
    elev: u8,
    /// How much of the cell's land is actually in blossom, 0..=255.
    ///
    /// Kept separate from `bloom` because the two answer different questions.
    /// Whether *anything* is flowering is what makes a small patch announce
    /// itself from across the island; how *much* is flowering is what decides
    /// how strongly the blossom colours the ground. Without this second number
    /// a single flowering tile tinted its whole block exactly as hard as a
    /// field in full bloom, so a district went cream at one zoom and green at
    /// the next.
    bloom_cover: u8,
}

struct Level {
    w: i32,
    h: i32,
    /// Tiles across one cell of this level.
    cell: i32,
    cells: Vec<Cell>,
}

impl Level {
    fn get(&self, x: i32, y: i32) -> Option<Cell> {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        Some(self.cells[(y as usize) * (self.w as usize) + x as usize])
    }
}

/// What one level-of-detail cell should be drawn as.
pub struct Block {
    /// Blended terrain colour, already dimmed in proportion to how much of the
    /// block is still unexplored.
    pub fill: Color32,
    /// A species in blossom within the block, if any.
    pub bloom: Option<Species>,
    /// Share of the block's land in blossom, 0..=1 — how hard the species
    /// colour should wash through the fill.
    pub bloom_cover: f32,
}

/// The pyramid itself. Cheap to hold: every level together is a third again the
/// size of the finest, and the finest is a quarter of the map's tile count at
/// six bytes a cell.
pub struct MapSummary {
    levels: Vec<Level>,
    /// World dimensions the pyramid was built for.
    dims: (i32, i32),
    /// Sim tick the last complete sweep finished on, for staleness.
    built_tick: u64,
    /// Calendar month the pyramid was built for, so the bloom summary re-bakes
    /// when the season turns rather than waiting out the refresh window.
    built_month: Option<Month>,
    /// Row of the finest level the next sweep step resumes at; zero when no
    /// sweep is in progress.
    cursor: i32,
}

impl Default for MapSummary {
    fn default() -> Self {
        Self::new()
    }
}

impl MapSummary {
    pub fn new() -> Self {
        Self {
            levels: Vec::new(),
            dims: (0, 0),
            built_tick: 0,
            built_month: None,
            cursor: 0,
        }
    }

    /// Bring the pyramid up to date, to be called once before sampling a frame.
    ///
    /// A new map (or a new month, which repaints every blossom) is summarised in
    /// full there and then, because a half-built pyramid would draw a map with a
    /// seam across it. Ordinary staleness — fog of war creeping outward as the
    /// bees fly — is caught up a band at a time instead, so the cost lands as a
    /// slice of a few frames rather than one visible stutter.
    pub fn refresh(&mut self, world: &World, tick: u64, month: Month) {
        if self.dims != (world.w, world.h) {
            self.allocate(world);
            self.dims = (world.w, world.h);
            self.built_month = None;
        }
        if self.levels.is_empty() {
            return;
        }
        let rows = self.levels[0].h;
        if self.built_month != Some(month) {
            self.resummarise(world, month, 0, rows);
            self.built_month = Some(month);
            self.built_tick = tick;
            self.cursor = 0;
            return;
        }
        if self.cursor == 0 && tick.saturating_sub(self.built_tick) < REFRESH_TICKS {
            return;
        }
        let from = self.cursor;
        let to = (from + BAND_ROWS).min(rows);
        self.resummarise(world, month, from, to);
        if to >= rows {
            self.built_tick = tick;
            self.cursor = 0;
        } else {
            self.cursor = to;
        }
    }

    /// The blended look of the level-of-detail cell `(cx, cy)` — the block of
    /// `lod × lod` tiles starting at `(cx·lod, cy·lod)`. `None` for a block
    /// wholly off the map, which the caller leaves as open sea.
    ///
    /// The block is covered by reading every cell of a level between a quarter
    /// and a half its size that overlaps it, each weighted by how much of the
    /// block it accounts for. That is at most five cells to a side, all from a
    /// small, cache-friendly array — cheaper than the nine scattered reads into
    /// the world's own tiles that this replaced — and nothing in the block is
    /// skipped, so the weights slide smoothly as `lod` changes rather than
    /// jumping to a different scattering of tiles.
    pub fn block(&self, cx: i32, cy: i32, lod: i32) -> Option<Block> {
        let (w, h) = self.dims;
        let x0 = (cx * lod).max(0);
        let y0 = (cy * lod).max(0);
        let x1 = (cx * lod + lod).min(w);
        let y1 = (cy * lod + lod).min(h);
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let level = self
            .levels
            .get(level_for(lod).min(self.levels.len().saturating_sub(1)))?;
        let s = level.cell;
        let (mut sum, mut cover) = ([0.0f32; 3], 0.0f32);
        let mut bloom = None;
        let mut best_share = 0.0f32;
        let mut blooming = 0.0f32;
        for ly in (y0 / s)..=((y1 - 1) / s) {
            let oy = (y1.min((ly + 1) * s) - y0.max(ly * s)) as f32;
            for lx in (x0 / s)..=((x1 - 1) / s) {
                let Some(c) = level.get(lx, ly) else { continue };
                let ox = (x1.min((lx + 1) * s) - x0.max(lx * s)) as f32;
                // Weight by the ground this cell contributes: how much of the
                // block it overlaps, and how much of it is on the map at all.
                let weight = ox * oy * (c.cover as f32 / 255.0);
                if weight <= 0.0 {
                    continue;
                }
                sum[0] += c.r as f32 * weight;
                sum[1] += c.g as f32 * weight;
                sum[2] += c.b as f32 * weight;
                cover += weight;
                let share = c.bloom_cover as f32 / 255.0;
                blooming += share * weight;
                if c.bloom.is_some() && (bloom.is_none() || share > best_share) {
                    bloom = c.bloom;
                    best_share = share;
                }
            }
        }
        if cover <= 0.0 {
            return None;
        }
        let f = |i: usize| (sum[i] / cover).round().clamp(0.0, 255.0) as u8;
        Some(Block {
            fill: Color32::from_rgb(f(0), f(1), f(2)),
            bloom,
            bloom_cover: (blooming / cover).clamp(0.0, 1.0),
        })
    }

    /// The slope through the level-of-detail cell `(cx, cy)`, in height per
    /// cell, for shading a zoomed-out map's relief.
    ///
    /// A plain point sample of the pyramid either side of the cell: shading
    /// only needs the lie of the land, and the careful area-weighted read
    /// [`Self::block`] does for colour would cost four times over for no
    /// visible gain.
    pub fn slope(&self, cx: i32, cy: i32, lod: i32) -> (f32, f32) {
        let Some(level) = self
            .levels
            .get(level_for(lod).min(self.levels.len().saturating_sub(1)))
        else {
            return (0.0, 0.0);
        };
        let s = level.cell;
        // Centre of the block, in cells of the level being read.
        let (lx, ly) = ((cx * lod + lod / 2) / s, (cy * lod + lod / 2) / s);
        // Step far enough to straddle the block, so the slope is the one across
        // the drawn hexagon rather than inside it.
        let step = ((lod / s) / 2).max(1);
        let at = |x: i32, y: i32| level.get(x, y).map(|c| c.elev as f32 / 255.0);
        let here = at(lx, ly).unwrap_or(0.0);
        let diff = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => (a - b) * 0.5,
            (Some(a), None) => a - here,
            (None, Some(b)) => here - b,
            (None, None) => 0.0,
        };
        // Reported per *tile*, so one exaggeration serves every zoom.
        let span = (step * s) as f32;
        (
            diff(at(lx + step, ly), at(lx - step, ly)) / span,
            diff(at(lx, ly + step), at(lx, ly - step)) / span,
        )
    }

    /// Size the levels for a world, discarding whatever was there before.
    fn allocate(&mut self, world: &World) {
        self.levels.clear();
        self.cursor = 0;
        let (mut w, mut h) = (div_up(world.w, 2), div_up(world.h, 2));
        for l in 0..LEVELS {
            if w < 1 || h < 1 {
                break;
            }
            self.levels.push(Level {
                w,
                h,
                cell: 1 << (l + 1),
                cells: vec![Cell::default(); (w as usize) * (h as usize)],
            });
            w = div_up(w, 2);
            h = div_up(h, 2);
        }
    }

    /// Re-summarise rows `from..to` of the finest level from the world itself,
    /// then fold that band up through the coarser levels.
    fn resummarise(&mut self, world: &World, month: Month, from: i32, to: i32) {
        let (w, h) = (self.levels[0].w, self.levels[0].h);
        let (from, to) = (from.max(0), to.min(h));
        for ry in from..to {
            for rx in 0..w {
                let cell = summarise_tiles(world, month, rx * 2, ry * 2);
                self.levels[0].cells[(ry as usize) * (w as usize) + rx as usize] = cell;
            }
        }
        let (mut from, mut to) = (from, to);
        for l in 1..self.levels.len() {
            // A band always starts on a cell boundary, but its far end may fall
            // mid-cell at the coarsest levels, so round outward to redo the
            // whole cell rather than half of it.
            from /= 2;
            to = div_up(to, 2);
            let (lower, upper) = self.levels.split_at_mut(l);
            let src = &lower[l - 1];
            let dst = &mut upper[0];
            let to = to.min(dst.h);
            for ry in from..to {
                for rx in 0..dst.w {
                    let cell = fold(src, rx * 2, ry * 2);
                    dst.cells[(ry as usize) * (dst.w as usize) + rx as usize] = cell;
                }
            }
        }
    }
}

/// Which level to read a `lod × lod` block from: one whose cells are between a
/// quarter and a half of the block across.
///
/// That keeps the read cheap — five cells to a side at most, however far out
/// the player zooms — while staying fine enough that the cells straddling the
/// block's edge, whose contents are only partly inside it, can't badly misstate
/// what the block holds. Reading a level as coarse as the block itself would be
/// cheaper still, but would let a feature near an edge count for a fraction of
/// its due, which shows as a small patch dimming and brightening between zoom
/// steps.
fn level_for(lod: i32) -> usize {
    let want = (lod / 2).max(2);
    let steps = (31 - want.leading_zeros()) as usize;
    (steps - 1).min(LEVELS - 1)
}

fn div_up(a: i32, b: i32) -> i32 {
    (a + b - 1) / b
}

/// Summarise the 2×2 tiles at `(x, y)` into a finest-level cell.
fn summarise_tiles(world: &World, month: Month, x: i32, y: i32) -> Cell {
    let (mut sum, mut hits) = ([0u32; 3], 0u32);
    let mut elev = 0u32;
    let mut bloom = None;
    let mut blooming = 0u32;
    for dy in 0..2 {
        for dx in 0..2 {
            let Some(tile) = world.get(x + dx, y + dy) else {
                continue;
            };
            // The same colour the close view gives this tile, shoals, river
            // shallows and all — see `world::ground_at`.
            let Some((base, _)) = super::world::ground_at(world, x + dx, y + dy) else {
                continue;
            };
            let col = if tile.explored { base } else { shadowed(base) };
            sum[0] += col.r() as u32;
            sum[1] += col.g() as u32;
            sum[2] += col.b() as u32;
            elev += (tile.elevation.clamp(0.0, 1.0) * 255.0) as u32;
            hits += 1;
            if tile.explored {
                // Only tiles whose flowers are actually in blossom this month
                // carry the bloom cue; off-season sites read bare.
                if let Some(f) = world.flowers(x + dx, y + dy).filter(|f| f.in_bloom(month)) {
                    blooming += 1;
                    if bloom.is_none() {
                        bloom = Some(f.species);
                    }
                }
            }
        }
    }
    if hits == 0 {
        return Cell::default();
    }
    Cell {
        r: (sum[0] / hits) as u8,
        g: (sum[1] / hits) as u8,
        b: (sum[2] / hits) as u8,
        cover: (hits * 255 / 4) as u8,
        elev: (elev / hits) as u8,
        bloom,
        bloom_cover: (blooming * 255 / hits) as u8,
    }
}

/// Fold the 2×2 cells at `(x, y)` of `src` into one cell of the level above.
fn fold(src: &Level, x: i32, y: i32) -> Cell {
    let (mut sum, mut cover) = ([0.0f32; 3], 0.0f32);
    let mut elev = 0.0f32;
    let mut bloom = None;
    let mut best_share = 0.0f32;
    let mut blooming = 0.0f32;
    for dy in 0..2 {
        for dx in 0..2 {
            let Some(c) = src.get(x + dx, y + dy) else {
                continue;
            };
            let w = c.cover as f32 / 255.0;
            if w <= 0.0 {
                continue;
            }
            sum[0] += c.r as f32 * w;
            sum[1] += c.g as f32 * w;
            sum[2] += c.b as f32 * w;
            elev += c.elev as f32 * w;
            cover += w;
            let share = c.bloom_cover as f32 / 255.0;
            blooming += share * w;
            // The species shown is the one with most of the ground under it,
            // rather than whichever child happened to be visited first.
            if c.bloom.is_some() && (bloom.is_none() || share > best_share) {
                bloom = c.bloom;
                best_share = share;
            }
        }
    }
    if cover <= 0.0 {
        return Cell::default();
    }
    let f = |i: usize| (sum[i] / cover).round().clamp(0.0, 255.0) as u8;
    Cell {
        r: f(0),
        g: f(1),
        b: f(2),
        // Children missing off the map's edge count as no ground at all, so a
        // cell straddling the grid's boundary keeps a fractional cover rather
        // than claiming to be a whole cell of map.
        cover: (cover / 4.0 * 255.0).round().clamp(0.0, 255.0) as u8,
        elev: (elev / cover).round().clamp(0.0, 255.0) as u8,
        bloom,
        bloom_cover: (blooming / cover * 255.0).round().clamp(0.0, 255.0) as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::terrain;
    use crate::sim::world::{Terrain, Tile};

    fn world(w: i32, h: i32) -> World {
        World {
            w,
            h,
            tiles: vec![
                Tile {
                    terrain: Terrain::Grass,
                    elevation: 0.5,
                    explored: false,
                };
                (w * h) as usize
            ],
            hive_pos: (0, 0),
            seed: 1,
            on_tasmania: false,
            flora_sites: Vec::new(),
            flora: Vec::new(),
            flora_at: Default::default(),
            flora_day: None,
            flora_plan: Vec::new(),
            active: Vec::new(),
        }
    }

    /// Set tile `(x, y)`'s terrain.
    fn put(w: &mut World, x: i32, y: i32, t: Terrain) {
        let i = (y * w.w + x) as usize;
        w.tiles[i].terrain = t;
    }

    #[test]
    fn a_coast_does_not_staircase_into_whole_cells() {
        // What keeps a shoreline from snapping to cell boundaries as the player
        // zooms out: a block holding both land and sea must read as neither.
        // This used to be done by washing mixed blocks toward a shoal colour,
        // on top of the shoal the tiles already carried — a double count that
        // made the map jump the moment tiles merged. Averaging alone gives it.
        let mut w = world(64, 64);
        for t in w.tiles.iter_mut() {
            t.explored = true;
        }
        // The waterline falls halfway through the block at cx == 2.
        for y in 0..64 {
            for x in 40..64 {
                put(&mut w, x, y, Terrain::Water);
            }
        }
        let s = built(&w);
        let at = |cx| s.block(cx, 1, 16).unwrap().fill;
        let (land, shore, sea) = (at(1), at(2), at(3));
        let apart = |a: Color32, b: Color32| {
            [(a.r(), b.r()), (a.g(), b.g()), (a.b(), b.b())]
                .into_iter()
                .map(|(x, y)| (x as i32 - y as i32).abs())
                .max()
                .unwrap()
        };
        assert!(
            apart(shore, land) > 8 && apart(shore, sea) > 8,
            "the straddling block reads as whole land or whole sea \
             (land {:?}, shore {:?}, sea {:?})",
            land,
            shore,
            sea
        );
    }

    #[test]
    fn a_coarse_cell_shows_the_colour_the_close_view_would() {
        // The zoomed-out map used to average the raw terrain ramp, so a creek
        // handed its block full ocean blue however the close view had been
        // tuned — the rivers could be fixed at tile scale and still swamp the
        // map one zoom step out.
        let mut w = world(32, 32);
        for t in w.tiles.iter_mut() {
            t.explored = true;
        }
        for y in 0..32 {
            put(&mut w, 16, y, Terrain::Water);
        }
        let fine = crate::gui::world::ground_at(&w, 16, 16).unwrap().0;
        let raw = terrain::ground(Terrain::Water, w.get(16, 16).unwrap().elevation, 0.5);
        assert!(
            (fine.b() as i32 - raw.b() as i32).abs() > 8,
            "the close view is not treating this creek as shallow at all"
        );
        // A block that is one part creek to three parts grass should sit near
        // that same mixture, not be dragged toward raw deep water.
        let block = built(&w).block(4, 4, 4).unwrap().fill;
        let grass = crate::gui::world::ground_at(&w, 14, 16).unwrap().0;
        let want = |f: fn(Color32) -> u8| (f(grass) as f32 * 3.0 + f(fine) as f32) / 4.0;
        for (name, f) in [
            ("r", (|c: Color32| c.r()) as fn(Color32) -> u8),
            ("g", |c: Color32| c.g()),
            ("b", |c: Color32| c.b()),
        ] {
            let got = f(block) as f32;
            assert!(
                (got - want(f)).abs() <= 12.0,
                "coarse {name} was {got:.0}, close view mixes to {:.0}",
                want(f)
            );
        }
    }

    fn built(world: &World) -> MapSummary {
        let mut s = MapSummary::new();
        s.refresh(world, 0, Month::January);
        s
    }

    /// Mark a `n × n` blob of tiles explored, as a first flight out of a new
    /// apiary leaves behind.
    fn explore(w: &mut World, x0: i32, y0: i32, n: i32) {
        for y in y0..y0 + n {
            for x in x0..x0 + n {
                w.tiles[(y * w.w + x) as usize].explored = true;
            }
        }
    }

    #[test]
    fn a_small_explored_blob_survives_every_zoom() {
        // The old sampler took nine points out of the block, so from lod 4 out
        // most tiles were never looked at — and a *different* part of the block
        // was missed at each zoom step. A small explored clearing therefore
        // appeared, changed shape and vanished as the player rolled the wheel.
        // Every tile must reach the map at every zoom.
        let mut w = world(96, 96);
        let (tx, ty) = (37, 53);
        explore(&mut w, tx, ty, 6);
        let s = built(&w);
        let dark = s.block(0, 0, 2).unwrap().fill;
        for lod in 2..=32 {
            let lit = s.block(tx / lod, ty / lod, lod).unwrap().fill;
            assert!(
                lit.r() > dark.r(),
                "the explored ground went missing at lod {lod}"
            );
        }
    }

    #[test]
    fn no_explored_ground_is_lost_as_the_zoom_steps() {
        // The real test of the pyramid: add up how much explored ground the
        // whole map shows at each level of detail. It must stay the same — the
        // patch spreads over fewer, coarser hexagons and dims accordingly, but
        // none of it goes missing and none is invented. The old sampler took
        // nine points out of each block, so from lod 4 out it dropped nearly
        // half the ground and dropped a different part of it at each step,
        // which is what made the map flicker as the player zoomed.
        let mut w = world(256, 256);
        explore(&mut w, 61, 67, 24);
        let s = built(&w);
        let base = terrain::ground(Terrain::Grass, 0.5, 0.5).r() as f32;
        for lod in 2..=32 {
            // Every block, with how much ground it stands for and whether the
            // explored patch reaches into it.
            let mut blocks = Vec::new();
            for cy in 0..div_up(w.h, lod) {
                for cx in 0..div_up(w.w, lod) {
                    let Some(b) = s.block(cx, cy, lod) else {
                        continue;
                    };
                    let (x0, y0) = (cx * lod, cy * lod);
                    let (x1, y1) = (w.w.min(x0 + lod), w.h.min(y0 + lod));
                    let touched = x0 < 61 + 24 && x1 > 61 && y0 < 67 + 24 && y1 > 67;
                    blocks.push((b.fill.r() as f32, ((x1 - x0) * (y1 - y0)) as f32, touched));
                }
            }
            // The fogged background, measured from the pyramid over all the
            // ground the patch never reaches. Recomputing it from `shadowed`
            // instead leaves the test a hostage to rounding: unexplored ground
            // outnumbers the patch a hundred to one here, so half a level of
            // error across it swamps the very thing being measured.
            let (mut bg, mut bg_tiles) = (0.0, 0.0);
            for &(fill, tiles, touched) in &blocks {
                if !touched {
                    bg += fill * tiles;
                    bg_tiles += tiles;
                }
            }
            let dark = bg / bg_tiles;
            let want = 24.0 * 24.0 * (base - dark);
            let shown: f32 = blocks
                .iter()
                .map(|&(fill, tiles, _)| (fill - dark) * tiles)
                .sum();
            let ratio = shown / want;
            assert!(
                (0.9..1.1).contains(&ratio),
                "lod {lod} showed {:.0}% of the explored ground",
                ratio * 100.0
            );
        }
    }

    #[test]
    fn a_whole_block_of_explored_ground_reads_as_explored() {
        // The other end of the scale: a block that is entirely explored must
        // come out at full terrain colour, not some blend with the fog.
        let mut w = world(64, 64);
        for t in w.tiles.iter_mut() {
            t.explored = true;
        }
        let s = built(&w);
        let base = terrain::ground(Terrain::Grass, 0.5, 0.5);
        // The per-tile colour variation survives into a small block's average,
        // so the tolerance has to allow for a few tiles' worth of it.
        for lod in [2, 3, 5, 8, 13, 32] {
            let fill = s.block(1, 1, lod).unwrap().fill;
            assert!(
                (fill.r() as i32 - base.r() as i32).abs() <= 10
                    && (fill.g() as i32 - base.g() as i32).abs() <= 10,
                "lod {lod} drew explored grass as {fill:?}"
            );
        }
    }

    #[test]
    fn blocks_off_the_map_are_left_as_sea() {
        let w = world(40, 40);
        let s = built(&w);
        assert!(s.block(-1, 0, 8).is_none());
        assert!(s.block(0, 5, 8).is_none(), "row 40.. is past the map");
        // A block straddling the edge still holds land, so it is drawn.
        assert!(s.block(4, 4, 9).is_some());
    }

    #[test]
    fn covering_a_block_stays_cheap_and_close_fitting() {
        // Reading a block must stay a handful of cells — this runs for every
        // hexagon of every frame — while the cells stay small enough relative
        // to the block that the ones straddling its edge can't misstate it.
        for lod in 2..=40 {
            let cell = 1 << (level_for(lod) + 1);
            let taps = div_up(lod, cell) + 1;
            assert!(taps <= 5, "lod {lod} reads {taps} cells to a side");
            assert!(cell <= lod.max(2), "lod {lod} reads cells of {cell}");
        }
    }

    #[test]
    fn a_stale_pyramid_catches_up_a_band_at_a_time() {
        // Fog spread after the last sweep shows up without a full rebuild, and
        // without stalling the frame it was noticed on.
        let mut w = world(64, 700);
        let mut s = built(&w);
        for t in w.tiles.iter_mut() {
            t.explored = true;
        }
        let dark = s.block(0, 0, 4).unwrap().fill;
        // Not yet due: the map still shows what it last swept.
        s.refresh(&w, REFRESH_TICKS - 1, Month::January);
        assert_eq!(s.block(0, 0, 4).unwrap().fill, dark);
        // Due now. Sweeping takes several steps, and finishes.
        let mut steps = 0;
        loop {
            s.refresh(&w, REFRESH_TICKS, Month::January);
            steps += 1;
            if s.cursor == 0 {
                break;
            }
            assert!(steps < 20, "the sweep never finished");
        }
        assert!(steps > 1, "the whole map was rebuilt in one go");
        assert!(s.block(0, 0, 4).unwrap().fill.r() > dark.r());
    }

    /// A patch of apple blossom covering `blooms` of the tiles in a `w × h`
    /// world, all of it explored.
    fn world_in_bloom(w: i32, h: i32, blooms: usize) -> World {
        use crate::sim::flora::Species;
        use crate::sim::world::FlowerPatch;
        let mut world = world(w, h);
        for t in world.tiles.iter_mut() {
            t.explored = true;
        }
        for i in 0..blooms as i32 {
            world.set_flowers(
                i % w,
                i / w,
                FlowerPatch {
                    species: Species::AppleBlossom,
                    density: 1.0,
                    pollen_ratio: 0.5,
                    nectar: 10.0,
                    max_nectar: 10.0,
                    pollen: 10.0,
                    max_pollen: 10.0,
                    color: (240, 240, 230),
                    regrowing: false,
                },
            );
        }
        world
    }

    #[test]
    fn a_block_reports_how_much_of_it_is_in_blossom() {
        // The number the map's colour leans on. Without it a single flowering
        // tile tinted its whole block exactly as hard as a field in full bloom,
        // so a district read green tile-by-tile and cream once the tiles
        // merged — the map changing colour as the player zoomed.
        let month = Month::September;

        let full = built(&world_in_bloom(16, 16, 16 * 16));
        let b = full.block(0, 0, 16).expect("on the map");
        assert!(b.bloom.is_some(), "a field in blossom reports its species");
        assert!(
            b.bloom_cover > 0.95,
            "a block wholly in flower should read as wholly in flower ({:.3})",
            b.bloom_cover
        );

        let sparse = built(&world_in_bloom(16, 16, 1));
        let b = sparse.block(0, 0, 16).expect("on the map");
        assert!(
            b.bloom.is_some(),
            "one flowering tile should still announce itself"
        );
        assert!(
            b.bloom_cover < 0.02,
            "but it should not claim the whole block ({:.3})",
            b.bloom_cover
        );
        let _ = month;
    }

    #[test]
    fn bloom_cover_is_zero_where_nothing_is_flowering() {
        let bare = built(&world_in_bloom(16, 16, 0));
        let b = bare.block(0, 0, 16).expect("on the map");
        assert!(b.bloom.is_none());
        assert_eq!(b.bloom_cover, 0.0);
    }
}
