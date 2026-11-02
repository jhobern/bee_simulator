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
//! Averaging millions of tiles is far too much to do per frame, so the pyramid
//! is built once and then kept up to date row by row: the world stamps each of
//! its rows whenever something the map can see changes there (see
//! [`World::row_epoch`]), and a refresh re-derives only the rows whose stamp
//! has moved since it last looked. On a quiet frame that is nothing at all; on
//! a busy one it is the handful of rows the bees are flying over. Only a new
//! map, a new month — which repaints every blossom at once — or a new ground
//! style costs a sweep of the whole island, and the last two are spread over
//! frames behind the pyramid already on screen (see [`SWEEP_ROWS`]).

use egui::Color32;
use rayon::prelude::*;

use super::palette::shadowed;
use super::terrain::GroundStyle;
use crate::sim::flora::Species;
use crate::sim::time::Month;
use crate::sim::world::{ELEV_FULL_SCALE_M, World};

/// Rows of the finest level re-derived in one refresh — 32 rows of the world,
/// some 85,000 tiles of Tasmania, a few milliseconds.
///
/// Almost every frame has far less than this owing, and most have none at all.
/// The cap is for the one moment that does: the turn of the game-day, when the
/// seasonal pass can move patches on thousands of rows at once. Those are real
/// changes, not the timer this cache used to run on, but re-deriving them all
/// in the frame that noticed would be the same stall by another name. Spread
/// instead, the island is right again inside a couple of seconds and no frame
/// pays more than a fraction of its budget.
///
/// Rows are taken in rotation from wherever the last refresh stopped, so a
/// corner of the map under constant change cannot starve the rest.
const BAND_ROWS: usize = 16;

/// Rows of the finest level a full re-derive takes per frame when it can be
/// spread: a month turn, a ground-style switch, or building ahead while the
/// map is zoomed in. A sweep of all of Tasmania in one frame was about 63 ms,
/// a visible hitch. In bands of 32 rows it is about 2.3 ms a frame over 43
/// frames; the first frame of a sweep also allocates the second pyramid, about
/// 7 ms. 64 rows halved the frames at about 4 ms each.
///
/// A multiple of `2^(LEVELS - 1)`, so that every coarser cell a band touches
/// has all its children inside bands already swept and folds up correctly.
const SWEEP_ROWS: i32 = 32;

/// How many levels to keep, the finest holding 2×2 tiles per cell. Four levels
/// reach 16 tiles to a cell, which is as coarse as any level of detail the map
/// draws as hexes has use for (see `MAX_LOD` in [`super::world`]).
const LEVELS: usize = 4;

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
/// The next pyramid stamp. See [`MapSummary::version`].
fn next_version() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub struct MapSummary {
    levels: Vec<Level>,
    /// World dimensions the pyramid was built for.
    dims: (i32, i32),
    /// The stamp each *world* row carried when it was last summarised, one
    /// entry per row of the map. Comparing against [`World::row_epoch`] says
    /// exactly which rows have to be re-derived; a row whose stamp has not
    /// moved cannot look different, so it is left alone.
    seen: Vec<u64>,
    /// Calendar month the pyramid was built for, so the bloom summary re-bakes
    /// when the season turns rather than waiting out the refresh window.
    built_month: Option<Month>,
    /// Ground style the pyramid's colours were derived with, so switching
    /// between terrain colour and the height tint re-bakes the whole map.
    ///
    /// The pyramid caches the *colour* each block came out as, not the tiles
    /// behind it, so without this the far-out view would keep showing the old
    /// style until something else happened to dirty it — the season turning,
    /// or the player exploring. A render setting has to take effect when it is
    /// changed.
    built_style: Option<GroundStyle>,
    /// World row the next search for changed rows starts at, so the work is
    /// shared round the map rather than always restarting at the top.
    cursor: i32,
    /// A fresh stamp every time any of the pyramid is re-derived.
    ///
    /// The far-out map is drawn entirely out of this pyramid, so a renderer
    /// holding on to the mesh it built from it needs to know when the pyramid
    /// has moved under it. The refresh is deliberately lazy — a band of rows
    /// at a time, on a timer — so "has the world changed?" is not the same
    /// question as "does the summary say something different?", and it is the
    /// latter that decides what gets drawn.
    ///
    /// Drawn from a counter shared by every summary in the process rather than
    /// counted per summary, so that two summaries can never offer the same
    /// stamp for different pyramids. Zero means nothing has been derived yet.
    version: u64,
    /// A full re-derive in progress, built a band of rows per frame beside the
    /// pyramid on screen and swapped in whole once finished, so the map never
    /// shows half of one month and half of the next.
    sweep: Option<Sweep>,
    /// The levels swapped out by the last finished sweep, kept so the next one
    /// need not allocate the whole pyramid again.
    spare: Vec<Level>,
}

/// A full re-derive of the pyramid for `month` and `style`, part done.
struct Sweep {
    levels: Vec<Level>,
    month: Month,
    style: GroundStyle,
    /// The next row of the finest level to derive.
    next: i32,
    /// Every world row's stamp when the sweep began. Rows that change during
    /// the sweep look stale against it afterwards, so the row-by-row path
    /// re-derives them, whether their band was swept before or after the change.
    seen: Vec<u64>,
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
            seen: Vec::new(),
            built_month: None,
            built_style: None,
            cursor: 0,
            version: 0,
            sweep: None,
            spare: Vec::new(),
        }
    }

    /// How many times the pyramid has been re-derived. See [`MapSummary::version`].
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Bring the pyramid up to date, to be called once before sampling a frame.
    ///
    /// The very first build is done there and then, because there is nothing
    /// else to draw. A new month (which repaints every blossom) or a new ground
    /// style is swept a band at a time beside the pyramid on screen, which
    /// keeps showing until the new one is whole: a half-built pyramid would
    /// draw a map with a seam across it. Everything else — fog of war creeping
    /// outward as the bees fly, a patch worked below the level at which it
    /// still reads as being in flower — moves one row of the world at a time,
    /// and only those rows are re-derived.
    pub fn refresh(&mut self, world: &World, style: GroundStyle, month: Month) {
        if !self.fit(world) {
            return;
        }
        if self.built_month.is_none() || self.built_style.is_none() {
            self.sweep(world, style, month, i32::MAX);
            return;
        }
        if self.built_month != Some(month) || self.built_style != Some(style) {
            self.sweep(world, style, month, SWEEP_ROWS);
            return;
        }
        let dirty = self.dirty_rows(world);
        if !dirty.is_empty() {
            self.resummarise(world, style, month, &dirty);
        }
    }

    /// Build ahead while the map is drawn tile by tile and the pyramid is not
    /// on screen, a band per call, so the first zoom-out (or the first after a
    /// month turn) finds it ready instead of building it all in one frame.
    ///
    /// Only whole sweeps are done here. Rows changing under the bees are left
    /// for [`Self::refresh`], which catches them up a band at a time.
    pub fn prewarm(&mut self, world: &World, style: GroundStyle, month: Month) {
        if !self.fit(world) {
            return;
        }
        if self.built_month != Some(month) || self.built_style != Some(style) {
            self.sweep(world, style, month, SWEEP_ROWS);
        }
    }

    /// Size the pyramid for `world`, starting afresh if its dimensions have
    /// changed. False if there is nothing to build.
    fn fit(&mut self, world: &World) -> bool {
        if self.dims != (world.w, world.h) {
            self.allocate(world);
            self.built_month = None;
            self.built_style = None;
            self.sweep = None;
        }
        self.dims.0 > 0 && self.dims.1 > 0
    }

    /// Carry a full re-derive for `month` and `style` on by up to `rows` rows
    /// of the finest level, starting one if none is under way for them, and
    /// swap it in once it is finished.
    fn sweep(&mut self, world: &World, style: GroundStyle, month: Month, rows: i32) {
        if self
            .sweep
            .as_ref()
            .is_none_or(|s| s.month != month || s.style != style)
        {
            let levels = match self.sweep.take() {
                Some(old) => old.levels,
                None if !self.spare.is_empty() => std::mem::take(&mut self.spare),
                None => self.blank_levels(),
            };
            self.sweep = Some(Sweep {
                levels,
                month,
                style,
                next: 0,
                seen: (0..world.h).map(|y| world.row_epoch(y)).collect(),
            });
        }
        let s = self.sweep.as_mut().expect("a sweep was just started");
        let h = s.levels[0].h;
        let end = s.next.saturating_add(rows).min(h);
        let band: Vec<i32> = (s.next..end).collect();
        derive(&mut s.levels, world, style, month, &band);
        s.next = end;
        if end < h {
            return;
        }
        let done = self.sweep.take().expect("the sweep being finished");
        self.spare = std::mem::replace(&mut self.levels, done.levels);
        self.seen = done.seen;
        self.built_month = Some(month);
        self.built_style = Some(style);
        self.version = next_version();
    }

    /// Up to [`BAND_ROWS`] rows of the finest level holding a world row that
    /// has changed since the last refresh, in ascending order — and, as a side
    /// effect, the point at which this refresh is recorded as having seen
    /// them. Rows left over are picked up by the next refresh, starting from
    /// where this one stopped.
    fn dirty_rows(&mut self, world: &World) -> Vec<i32> {
        let mut dirty = Vec::new();
        let h = world.h;
        if h <= 0 {
            return dirty;
        }
        let start = self.cursor.rem_euclid(h);
        for k in 0..h {
            if dirty.len() >= BAND_ROWS {
                break;
            }
            let y = (start + k) % h;
            self.cursor = (y + 1) % h;
            if self.seen[y as usize] == world.row_epoch(y) {
                continue;
            }
            // Summarising a row of the finest level reads both world rows
            // under it as they stand now, so both count as seen.
            let ry = y / 2;
            for yy in [ry * 2, ry * 2 + 1] {
                if yy < h {
                    self.seen[yy as usize] = world.row_epoch(yy);
                }
            }
            dirty.push(ry);
        }
        dirty.sort_unstable();
        dirty.dedup();
        dirty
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
        // Back to metres. The pyramid stores height as a byte code against
        // `ELEV_FULL_SCALE_M`, but the relief is shaded by an exaggeration
        // expressed in metres, so handing it the bare 0..1 code made every
        // merged cell read as flat ground: the shading came out 1600x too
        // weak, and the map lost all of its relief the moment a zoom step
        // merged tiles. The close view kept its own, because it reads
        // `Tile::elevation` directly and that is already in metres.
        let at = |x: i32, y: i32| {
            level
                .get(x, y)
                .map(|c| c.elev as f32 / 255.0 * ELEV_FULL_SCALE_M)
        };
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

    /// Size the levels for a world, discarding whatever was there before. The
    /// blank levels wait in `spare` for the first sweep to fill.
    fn allocate(&mut self, world: &World) {
        self.version = next_version();
        self.levels.clear();
        self.seen = vec![0; world.h.max(0) as usize];
        self.dims = (world.w, world.h);
        self.spare = self.blank_levels();
    }

    /// An empty pyramid sized for the map in `dims`.
    fn blank_levels(&self) -> Vec<Level> {
        let mut levels = Vec::new();
        let (mut w, mut h) = (div_up(self.dims.0, 2), div_up(self.dims.1, 2));
        for l in 0..LEVELS {
            if w < 1 || h < 1 {
                break;
            }
            levels.push(Level {
                w,
                h,
                cell: 1 << (l + 1),
                cells: vec![Cell::default(); (w as usize) * (h as usize)],
            });
            w = div_up(w, 2);
            h = div_up(h, 2);
        }
        levels
    }

    /// Re-derive the given rows of the pyramid on screen. `rows` must be
    /// ascending.
    fn resummarise(&mut self, world: &World, style: GroundStyle, month: Month, rows: &[i32]) {
        self.version = next_version();
        derive(&mut self.levels, world, style, month, rows);
    }
}

/// Re-summarise the given rows of the finest level from the world itself, then
/// fold them up through the coarser levels. `rows` must be ascending.
///
/// A coarse cell is rebuilt from all four of its children, clean ones included,
/// so re-deriving a single row leaves every level exactly as a sweep of the
/// whole map would have — no seam where a rebuilt row meets its neighbour.
fn derive(levels: &mut [Level], world: &World, style: GroundStyle, month: Month, rows: &[i32]) {
    if levels.is_empty() || rows.is_empty() {
        return;
    }
    let (w, h) = (levels[0].w, levels[0].h);
    let mut wanted = vec![false; h.max(0) as usize];
    for &ry in rows {
        if (0..h).contains(&ry) {
            wanted[ry as usize] = true;
        }
    }
    // Rows of the finest level are independent, and a full sweep of the
    // island is half a second on one core, so they are fanned out.
    levels[0]
        .cells
        .par_chunks_mut(w as usize)
        .enumerate()
        .filter(|(ry, _)| wanted[*ry])
        .for_each(|(ry, row)| {
            for (rx, cell) in row.iter_mut().enumerate() {
                *cell = summarise_tiles(world, style, month, rx as i32 * 2, ry as i32 * 2);
            }
        });
    let mut rows = rows.to_vec();
    let mut parents = Vec::with_capacity(rows.len());
    for l in 1..levels.len() {
        parents.clear();
        for &r in &rows {
            let p = r / 2;
            if parents.last() != Some(&p) {
                parents.push(p);
            }
        }
        std::mem::swap(&mut rows, &mut parents);
        let (lower, upper) = levels.split_at_mut(l);
        let src = &lower[l - 1];
        let dst = &mut upper[0];
        for &ry in &rows {
            if ry < 0 || ry >= dst.h {
                continue;
            }
            for rx in 0..dst.w {
                let cell = fold(src, rx * 2, ry * 2);
                dst.cells[(ry as usize) * (dst.w as usize) + rx as usize] = cell;
            }
        }
    }
}

/// How hard to lean on the relief shading for a `lod × lod` block, so a
/// merged hexagon's hillside bites as hard as the tiles it stands for.
///
/// A coarse slope is read from a pyramid level whose height is an average,
/// and averaging flattens, so each level's slopes are gentler than the one
/// below. The strength that compensates was measured, not tuned by eye: the
/// mean of `|shade − 1|` over every land cell, coarse against the mean of the
/// fine tiles beneath it, solved for a ratio of 1. On Tasmania (seed 42) it
/// steps with the level read, not with `lod` itself. Lods sharing a level
/// share a value to within 0.01:
///
/// | level read (lods) | 0 (2–6) | 1 (8–12) | 2 (16–24) | 3 (32–40) |
/// |---|---|---|---|---|
/// | Central Highlands | 1.20 | 1.50 | 2.16 | 3.42–3.72 |
/// | whole island | 1.29 | 1.70 | 2.38 | 3.49–3.71 |
///
/// Those are at the default exaggeration. Across the slider's working range
/// (6 to 24) the best value moves by about ±5%, small next to the spread
/// between the two windows, so one table serves the whole dial. This replaced a
/// flat 1.45, which overshot by 13% close in and bit at under half strength
/// at the furthest zooms. `coarse_relief_holds_its_bite_at_every_zoom` pins it.
pub fn relief_strength(lod: i32) -> f32 {
    const BY_LEVEL: [f32; LEVELS] = [1.25, 1.6, 2.25, 3.6];
    if lod <= 1 {
        return 1.0;
    }
    BY_LEVEL[level_for(lod)]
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
fn summarise_tiles(world: &World, style: GroundStyle, month: Month, x: i32, y: i32) -> Cell {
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
            let Some((base, _)) = super::world::ground_at(world, style, x + dx, y + dy) else {
                continue;
            };
            let seen = world.explored(x + dx, y + dy);
            let col = if seen { base } else { shadowed(base) };
            sum[0] += col.r() as u32;
            sum[1] += col.g() as u32;
            sum[2] += col.b() as u32;
            elev +=
                (tile.elevation.clamp(0.0, ELEV_FULL_SCALE_M) / ELEV_FULL_SCALE_M * 255.0) as u32;
            hits += 1;
            if seen {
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
    use crate::App;
    use crate::gui::terrain;
    use crate::sim::MapKind;
    use crate::sim::world::Terrain;

    /// What the cold build, a month turn and a style switch each cost on the
    /// real island. A cold build with nothing to show is one frame; the others
    /// (and building ahead) are swept a band a frame, so what counts is the
    /// worst frame and how many frames the sweep takes.
    #[test]
    #[ignore = "pyramid timing diagnostic; run with --release --ignored --nocapture"]
    fn pyramid_full_rebuild_timings() {
        use rand::{SeedableRng, rngs::StdRng};
        use std::time::{Duration, Instant};
        let mut rng = StdRng::seed_from_u64(42);
        let w = World::tasmania(42, &mut rng);
        println!("  world {}x{} sites {}", w.w, w.h, w.flora_at.len());
        // Frames until `s` has swapped in a whole pyramid, the worst of them
        // and their mean.
        let sweep = |s: &mut MapSummary, f: &dyn Fn(&mut MapSummary)| {
            let (mut frames, mut worst, mut total) = (0u32, Duration::ZERO, Duration::ZERO);
            while frames == 0 || s.sweep.is_some() {
                let t = Instant::now();
                f(s);
                worst = worst.max(t.elapsed());
                total += t.elapsed();
                frames += 1;
            }
            (frames, worst, total / frames)
        };
        for _ in 0..3 {
            let mut s = MapSummary::new();
            let t = Instant::now();
            s.refresh(&w, GroundStyle::Natural, Month::January);
            let cold = t.elapsed();
            let ahead = sweep(&mut MapSummary::new(), &|s| {
                s.prewarm(&w, GroundStyle::Natural, Month::January)
            });
            let month = sweep(&mut s, &|s| {
                s.refresh(&w, GroundStyle::Natural, Month::February)
            });
            let style = sweep(&mut s, &|s| {
                s.refresh(&w, GroundStyle::Hypsometric, Month::February)
            });
            let t = Instant::now();
            s.refresh(&w, GroundStyle::Hypsometric, Month::February);
            let quiet = t.elapsed();
            println!(
                "  cold {cold:?}  ahead {} frames worst {:?} mean {:?}  month {} worst {:?} \
                 mean {:?}  style {} worst {:?} mean {:?}  quiet {quiet:?}",
                ahead.0, ahead.1, ahead.2, month.0, month.1, month.2, style.0, style.1, style.2
            );
        }
    }

    fn world(w: i32, h: i32) -> World {
        World::flat(w, h, Terrain::Grass, 800.0)
    }

    /// Set tile `(x, y)`'s terrain.
    fn put(w: &mut World, x: i32, y: i32, t: Terrain) {
        w.get_mut(x, y).unwrap().terrain = t;
    }

    #[test]
    fn a_merged_cell_is_shaded_as_steeply_as_the_close_view_would_be() {
        // The relief is shaded from a slope in **metres per tile**, because its
        // exaggeration is expressed against `ELEV_FULL_SCALE_M`. The pyramid
        // stores height as a 0..255 code against that same full scale, so
        // reading the code back without undoing the scaling handed the shader a
        // slope 1600x too shallow and every merged cell came out flat — the map
        // kept its relief close up and lost all of it one zoom step out.
        //
        // Build a ramp of a known gradient and check the pyramid reports it,
        // rather than some fixed fraction of it.
        let mut w = world(128, 128);
        w.set_all_explored(true);
        // 4 m of rise per tile eastward: gentle country, but far above the
        // noise floor of a byte-quantised 0..1600 m scale.
        const RISE_PER_TILE: f32 = 4.0;
        for y in 0..128 {
            for x in 0..128 {
                w.get_mut(x, y).unwrap().elevation = x as f32 * RISE_PER_TILE;
            }
        }
        let s = built(&w);
        for lod in [2, 4, 8, 16] {
            // Always ask about the cell holding the middle of the map, so a
            // coarse lod does not step off the edge and read sea.
            let c = 64 / lod;
            let (dzdx, dzdy) = s.slope(c, c, lod);
            assert!(
                (dzdx - RISE_PER_TILE).abs() < RISE_PER_TILE * 0.35,
                "lod {lod}: slope {dzdx} m/tile, expected about {RISE_PER_TILE} \
                 — a merged cell is being shaded against the wrong units"
            );
            assert!(
                dzdy.abs() < RISE_PER_TILE * 0.35,
                "lod {lod}: a north-south slope of {dzdy} on flat country"
            );
        }
    }

    #[test]
    fn a_coast_does_not_staircase_into_whole_cells() {
        // What keeps a shoreline from snapping to cell boundaries as the player
        // zooms out: a block holding both land and sea must read as neither.
        // This used to be done by washing mixed blocks toward a shoal colour,
        // on top of the shoal the tiles already carried — a double count that
        // made the map jump the moment tiles merged. Averaging alone gives it.
        let mut w = world(64, 64);
        w.set_all_explored(true);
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
        w.set_all_explored(true);
        for y in 0..32 {
            put(&mut w, 16, y, Terrain::Water);
        }
        let fine = crate::gui::world::ground_at(&w, GroundStyle::Natural, 16, 16)
            .unwrap()
            .0;
        let raw = terrain::ground(
            GroundStyle::Natural,
            Terrain::Water,
            w.get(16, 16).unwrap().elevation,
            0.5,
        );
        assert!(
            (fine.b() as i32 - raw.b() as i32).abs() > 8,
            "the close view is not treating this creek as shallow at all"
        );
        // A block that is one part creek to three parts grass should sit near
        // that same mixture, not be dragged toward raw deep water.
        let block = built(&w).block(4, 4, 4).unwrap().fill;
        let grass = crate::gui::world::ground_at(&w, GroundStyle::Natural, 14, 16)
            .unwrap()
            .0;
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
        s.refresh(world, GroundStyle::Natural, Month::January);
        s
    }

    /// Mark a `n × n` blob of tiles explored, as a first flight out of a new
    /// apiary leaves behind. Goes through [`World::reveal`], the same door the
    /// bees use, so the rows are stamped as changed.
    fn explore(w: &mut World, x0: i32, y0: i32, n: i32) {
        for y in y0..y0 + n {
            for x in x0..x0 + n {
                w.reveal(x, y);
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
        let base = terrain::ground(GroundStyle::Natural, Terrain::Grass, 800.0, 0.5).r() as f32;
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
        w.set_all_explored(true);
        let s = built(&w);
        let base = terrain::ground(GroundStyle::Natural, Terrain::Grass, 800.0, 0.5);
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

    /// Paint a recognisable colour straight into a finest-level cell, so a
    /// later refresh that re-derives that row can be told from one that
    /// leaves it alone.
    fn poison(s: &mut MapSummary, rx: i32, ry: i32) -> Cell {
        let w = s.levels[0].w;
        let mark = Cell {
            r: 1,
            g: 2,
            b: 3,
            cover: 255,
            elev: 7,
            bloom: None,
            bloom_cover: 0,
        };
        s.levels[0].cells[(ry * w + rx) as usize] = mark;
        mark
    }

    #[test]
    fn only_the_rows_that_changed_are_re_derived() {
        // Replaces the old `a_stale_pyramid_catches_up_a_band_at_a_time`,
        // which pinned the timer this cache no longer runs on: it swept the
        // whole of Tasmania every 120 ticks, a band to a frame, and the player
        // felt the island bog down every game-hour and a half for it.
        //
        // The invariant that replaces it is the stronger one. Fog spread since
        // the last look must show up at once — not a band at a time, and not
        // after a wait — while ground that has not changed must not be read
        // again at all. A cell painted by hand into an untouched row survives
        // the refresh; if the sweep still ran over everything, it wouldn't.
        let mut w = world(64, 700);
        let mut s = built(&w);
        let dark = s.block(0, 0, 4).unwrap().fill;

        // Nothing has moved: the refresh is a no-op, marked cell and all.
        let mark = poison(&mut s, 3, 300);
        s.refresh(&w, GroundStyle::Natural, Month::January);
        assert_eq!(
            s.levels[0].cells[(300 * s.levels[0].w + 3) as usize],
            mark,
            "an unchanged map was summarised again"
        );

        // A bee lifts the fog over the top-left corner. One refresh shows it:
        // a handful of rows is well inside what a single refresh takes on.
        explore(&mut w, 0, 0, 8);
        s.refresh(&w, GroundStyle::Natural, Month::January);
        assert!(
            s.block(0, 0, 4).unwrap().fill.r() > dark.r(),
            "the fog the bee lifted never reached the map"
        );
        assert_eq!(
            s.levels[0].cells[(300 * s.levels[0].w + 3) as usize],
            mark,
            "rows nowhere near the change were re-derived too"
        );
    }

    #[test]
    fn a_change_sweeping_the_whole_map_is_caught_up_over_several_frames() {
        // A day's turn of the seasons moves patches on thousands of rows at
        // once. Every one is a real change, so there is no timer to blame —
        // but re-deriving them all in the frame that noticed would be the same
        // stall by another name. The catch-up is bounded per refresh, shared
        // round the map so no part of it starves, and it finishes.
        let mut w = world(64, 700);
        let mut s = built(&w);
        let dark = s.block(0, 0, 4).unwrap().fill;
        for y in 0..w.h {
            for x in 0..w.w {
                w.reveal(x, y);
            }
        }
        s.refresh(&w, GroundStyle::Natural, Month::January);
        let mut lit = 0;
        let rows = s.levels[0].h;
        for _ in 0..rows {
            if s.block(0, (rows - 1) / 2, 4).unwrap().fill.r() > dark.r() {
                break;
            }
            lit += 1;
            s.refresh(&w, GroundStyle::Natural, Month::January);
        }
        assert!(lit > 1, "the whole map was caught up in one frame");
        settle(&mut s, &w, Month::January);
        assert_matches_a_full_rebuild(&s, &w, Month::January, "after a map-wide change");
    }

    #[test]
    fn a_coarse_level_has_no_seam_where_a_single_row_was_re_derived() {
        // The banded sweep existed because a half-built pyramid draws a seam
        // across the map. Row-at-a-time updating has to be free of that by
        // construction: every level a changed row reaches must come out
        // exactly as a sweep of the whole map would have left it.
        let mut w = world(96, 96);
        let mut s = built(&w);
        explore(&mut w, 40, 45, 3);
        s.refresh(&w, GroundStyle::Natural, Month::January);
        let whole = built(&w);
        for l in 0..s.levels.len() {
            assert_eq!(
                s.levels[l].cells, whole.levels[l].cells,
                "level {l} differs from a full rebuild"
            );
        }
    }

    #[test]
    fn a_patch_worked_out_stops_colouring_the_map() {
        // The other input that changes under the player: a forager drawing a
        // patch below the level at which it still reads as being in flower.
        // Out of season that is what takes the blossom off the map, and it
        // used to wait out the refresh timer.
        let mut w = world_in_bloom(16, 16, 16 * 16);
        // A month apple blossom is out of bloom in, so the patches read as in
        // flower only for as long as they hold forage.
        let month = Month::February;
        let mut s = MapSummary::new();
        s.refresh(&w, GroundStyle::Natural, month);
        assert!(
            s.block(0, 0, 16).unwrap().bloom_cover > 0.95,
            "the field should start in full flower"
        );
        for y in 0..16 {
            for x in 0..16 {
                let mut f = w.forage_mut(x, y).unwrap();
                f.nectar = 0.0;
                f.pollen = 0.0;
            }
        }
        s.refresh(&w, GroundStyle::Natural, month);
        let b = s.block(0, 0, 16).unwrap();
        assert!(
            b.bloom.is_none() && b.bloom_cover == 0.0,
            "a stripped field is still drawn in blossom ({:?}, cover {:.3})",
            b.bloom,
            b.bloom_cover
        );
    }

    /// Switching the ground style has to repaint the pyramid at once.
    ///
    /// The pyramid caches the colour each block came out as, not the tiles
    /// behind it, and nothing stamps a row when a render setting changes — the
    /// world has not moved. Without the style in the cache key the far-out map
    /// would keep showing the old style until the season turned or the player
    /// explored something, which is a render setting silently not taking
    /// effect.
    #[test]
    fn a_change_of_ground_style_repaints_the_whole_pyramid() {
        let w = world_in_bloom(16, 16, 16 * 16);
        let mut s = MapSummary::new();
        s.refresh(&w, GroundStyle::Natural, Month::September);
        let natural: Vec<_> = s.levels.iter().map(|l| l.cells.clone()).collect();

        s.refresh(&w, GroundStyle::Hypsometric, Month::September);
        for l in 0..s.levels.len() {
            let mut fresh = MapSummary::new();
            fresh.refresh(&w, GroundStyle::Hypsometric, Month::September);
            assert_eq!(
                s.levels[l].cells, fresh.levels[l].cells,
                "level {l} was not repainted for the new ground style"
            );
        }
        assert!(
            s.levels
                .iter()
                .zip(&natural)
                .any(|(now, before)| now.cells != *before),
            "the tint has to actually change the map, or the test proves nothing"
        );

        // And switching back is just as prompt.
        s.refresh(&w, GroundStyle::Natural, Month::September);
        for (l, before) in natural.iter().enumerate() {
            assert_eq!(
                s.levels[l].cells, *before,
                "level {l} did not come back to the terrain colours"
            );
        }
    }

    #[test]
    fn a_change_of_month_repaints_every_blossom() {
        // Nothing stamps a row when the calendar moves — the month is the
        // same for all of them — so the month is still watched in its own
        // right, and moving it rebuilds the lot.
        let w = world_in_bloom(16, 16, 16 * 16);
        let mut s = MapSummary::new();
        s.refresh(&w, GroundStyle::Natural, Month::September);
        let september = s.block(0, 0, 16).unwrap();
        assert!(september.bloom.is_some());
        // Apple blossom is out of flower in February, and these fixture
        // patches are stocked, so what changes is the ground they colour...
        s.refresh(&w, GroundStyle::Natural, Month::February);
        for l in 0..s.levels.len() {
            let mut fresh = MapSummary::new();
            fresh.refresh(&w, GroundStyle::Natural, Month::February);
            assert_eq!(
                s.levels[l].cells, fresh.levels[l].cells,
                "level {l} was not repainted for the new month"
            );
        }
    }

    /// A month turn on a map too big for one band keeps the old pyramid on
    /// screen until the new one is whole, then swaps it in, and a row that
    /// changes part-way through is still caught afterwards.
    #[test]
    fn a_month_turn_is_swept_a_band_a_frame_behind_the_old_pyramid() {
        let mut w = world_in_bloom(8, 640, 8 * 640);
        let mut s = MapSummary::new();
        s.refresh(&w, GroundStyle::Natural, Month::September);
        let september: Vec<_> = s.levels.iter().map(|l| l.cells.clone()).collect();
        let version = s.version();

        let bands = (s.levels[0].h as usize).div_ceil(SWEEP_ROWS as usize);
        assert!(bands >= 4, "the map must take several bands to sweep");
        for band in 1..bands {
            s.refresh(&w, GroundStyle::Natural, Month::February);
            assert_eq!(
                s.version(),
                version,
                "band {band}: the half-built pyramid was put on screen"
            );
            for (l, before) in september.iter().enumerate() {
                assert_eq!(s.levels[l].cells, *before, "band {band}: level {l} moved");
            }
            if band == 1 {
                // Already swept: only the row-by-row path can catch this.
                w.set_explored(3, 5, false);
            }
        }
        s.refresh(&w, GroundStyle::Natural, Month::February);
        assert_ne!(
            s.version(),
            version,
            "the finished sweep was not swapped in"
        );
        settle(&mut s, &w, Month::February);
        assert_matches_a_full_rebuild(&s, &w, Month::February, "after the sweep");
    }

    /// Building ahead while zoomed in leaves the first zoom-out nothing to do
    /// but draw, and a zoom-out before it is done finishes it there and then.
    #[test]
    fn a_pyramid_built_ahead_is_ready_for_the_first_zoom_out() {
        let w = world_in_bloom(8, 640, 8 * 640);
        let mut part = MapSummary::new();
        part.prewarm(&w, GroundStyle::Natural, Month::September);
        assert!(part.sweep.is_some() && part.built_month.is_none());
        part.refresh(&w, GroundStyle::Natural, Month::September);
        assert!(
            part.sweep.is_none(),
            "the zoom-out left the build unfinished"
        );
        assert_matches_a_full_rebuild(&part, &w, Month::September, "finished on zoom-out");

        let mut ahead = MapSummary::new();
        for _ in 0..(640 / 2usize).div_ceil(SWEEP_ROWS as usize) {
            ahead.prewarm(&w, GroundStyle::Natural, Month::September);
        }
        assert_eq!(ahead.built_month, Some(Month::September));
        let version = ahead.version();
        ahead.refresh(&w, GroundStyle::Natural, Month::September);
        assert_eq!(ahead.version(), version, "the zoom-out re-derived the map");
        assert_matches_a_full_rebuild(&ahead, &w, Month::September, "built ahead");
    }

    /// A patch of apple blossom covering `blooms` of the tiles in a `w × h`
    /// world, all of it explored.
    fn world_in_bloom(w: i32, h: i32, blooms: usize) -> World {
        use crate::sim::flora::Species;
        use crate::sim::world::FlowerPatch;
        let mut world = world(w, h);
        world.set_all_explored(true);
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
                    forced_bloom: false,
                },
            );
        }
        world
    }

    /// Assert a pyramid kept up to date row by row is indistinguishable from
    /// one built from scratch — at every level, cell for cell. This is the
    /// test that would catch a change to the world nobody remembered to stamp
    /// a row for.
    /// Refresh until the pyramid has caught up, as a run of frames would.
    /// A refresh re-derives at most [`BAND_ROWS`] rows, so a change sweeping
    /// the whole map takes a few turns to land.
    fn settle(s: &mut MapSummary, world: &World, month: Month) {
        let turns = (world.h as usize).div_ceil(BAND_ROWS) + 2;
        for _ in 0..turns {
            s.refresh(world, GroundStyle::Natural, month);
        }
    }

    fn assert_matches_a_full_rebuild(s: &MapSummary, world: &World, month: Month, when: &str) {
        let mut fresh = MapSummary::new();
        fresh.refresh(world, GroundStyle::Natural, month);
        for l in 0..fresh.levels.len() {
            let (got, want) = (&s.levels[l].cells, &fresh.levels[l].cells);
            let wrong = got
                .iter()
                .zip(want)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .count();
            assert_eq!(wrong, 0, "{when}: {wrong} cells of level {l} are stale");
        }
    }

    #[test]
    fn a_day_of_play_leaves_the_map_exactly_as_a_rebuild_would() {
        // The whole design in one assertion. Run the game — bees flying,
        // fog lifting, patches worked down and growing back, the flora pass
        // turning over at the day boundary — refreshing the pyramid every tick
        // as the overworld does, and it must come out identical to a pyramid
        // built from the finished world. Anything the sim changes without
        // stamping its row shows up here as a stale cell.
        let mut app = App::with_seed_map(100, MapKind::Procedural { w: 60, h: 40 });
        let mut s = MapSummary::new();
        s.refresh(&app.world, GroundStyle::Natural, app.clock.month());
        let explored = |app: &App| app.world.explored_count();
        let before = explored(&app);
        for _ in 0..6000 {
            app.tick();
            s.refresh(&app.world, GroundStyle::Natural, app.clock.month());
        }
        assert!(
            explored(&app) > before,
            "the bees never went anywhere, so this proves nothing"
        );
        settle(&mut s, &app.world, app.clock.month());
        assert_matches_a_full_rebuild(&s, &app.world, app.clock.month(), "after three days");
    }

    #[test]
    fn a_restored_save_is_not_drawn_through_the_old_map() {
        // A cache outlives the world it was built from: loading a game
        // replaces the world under it with the same dimensions in the same
        // month, so nothing else about it looks different. Every row of the
        // restored world has to read as news, or the player goes on seeing the
        // fog and blossom of the game they just left.
        let mut app = App::with_seed_map(100, MapKind::Procedural { w: 60, h: 40 });
        for _ in 0..6000 {
            app.tick();
        }
        let bytes = app.encode_save().expect("a save should encode");

        // A second game on the same map, far less of it explored, with a
        // pyramid that has been kept up to date all along.
        let mut other = App::with_seed_map(100, MapKind::Procedural { w: 60, h: 40 });
        let mut s = MapSummary::new();
        for _ in 0..200 {
            other.tick();
            s.refresh(&other.world, GroundStyle::Natural, other.clock.month());
        }
        other.apply_snapshot(App::decode_save(&bytes).expect("a save should decode"));
        settle(&mut s, &other.world, other.clock.month());
        assert_matches_a_full_rebuild(&s, &other.world, other.clock.month(), "after a load");
        assert!(
            other.world.explored_count() > 100,
            "the restored game should have real ground explored to show"
        );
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
