use noise::{Fbm, NoiseFn, Perlin};
use rand::{Rng, RngExt, SeedableRng, rngs::StdRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::flora::{
    LandmarkSite, Plot, Species, TilePlants, day_coord, frac, landmark_plot, landmark_sites,
    pick_species_form, procedural_flora, region_flora, tile_plants,
};
use super::hex;
use super::tasmania::{TAS_SCALE, region_of};
use super::time::{Clock, Month, Season};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Terrain {
    Grass,
    Meadow,
    Forest,
    Water,
    Hill,
}

impl Terrain {
    pub fn name(self) -> &'static str {
        match self {
            Terrain::Grass => "Grassland",
            Terrain::Meadow => "Meadow",
            Terrain::Forest => "Forest",
            Terrain::Water => "Water",
            Terrain::Hill => "Hill",
        }
    }
}

/// A patch of flowers sitting on a tile (meadow flowers or a flowering tree).
/// `nectar`/`pollen` are the *currently available* units; they regenerate over
/// time toward their maxima depending on season and daylight.
///
/// Regrowth is driven by a work queue rather than a sweep: a patch only costs
/// anything while it is actually recovering (see [`World::active`]). A patch
/// sitting at its seasonal ceiling that no bee has touched is free.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct FlowerPatch {
    /// Which plant this patch is — sets its bloom window, forage character and
    /// look (see [`super::flora::Species`]).
    pub species: Species,
    /// Fraction of the tile covered in flowers (0..=1).
    pub density: f32,
    /// Of the flowers, the share oriented toward pollen vs nectar (0..=1).
    pub pollen_ratio: f32,
    pub nectar: f32,
    pub max_nectar: f32,
    pub pollen: f32,
    pub max_pollen: f32,
    /// Display colour of the blossoms.
    pub color: (u8, u8, u8),
    /// Whether this patch is in [`World::active`], i.e. away from its seasonal
    /// target and so still being regenerated. Derived state: never saved, and
    /// rebuilt by [`World::wake_all_flora`].
    #[serde(skip)]
    pub regrowing: bool,
}

impl FlowerPatch {
    pub fn has_nectar(&self) -> bool {
        self.nectar >= 1.0
    }
    pub fn has_pollen(&self) -> bool {
        self.pollen >= 1.0
    }
    /// Whether the patch should read as *in blossom* right now: either its
    /// species is in its bloom window this month, or it still has forage on
    /// offer. Off-season and depleted patches return `false`, so the map and
    /// forage view can draw the tile bare (bare trees, no blossom, no bees).
    pub fn in_bloom(&self, month: Month) -> bool {
        self.species.bloom(month) > 0.0 || self.has_nectar() || self.has_pollen()
    }

    /// Everything about a patch the map draws it by: which blossom it shows,
    /// and whether it has forage enough to read as in flower out of season
    /// (see [`FlowerPatch::in_bloom`]). Levels move constantly; this changes
    /// hardly ever, and it is this that a row is stamped for.
    fn look(&self) -> (Species, bool, bool) {
        (self.species, self.has_nectar(), self.has_pollen())
    }

    /// This patch's seasonal ceilings at calendar position `t` — what regrowth
    /// climbs toward, and decays back to once the species is out of bloom. See
    /// [`crate::sim::flora::day_coord`]: `t` moves every game-day, so a flow
    /// builds and fades over days rather than stepping on the first of the
    /// month.
    fn targets(&self, t: f32) -> (f32, f32) {
        let bloom = self.species.bloom_at(t);
        (self.max_nectar * bloom, self.max_pollen * bloom)
    }

    /// Whether the patch is close enough to its seasonal target to come off the
    /// regrowth queue. Callers snap it exactly onto the target when this is
    /// true, so a rested patch compares equal to its ceiling.
    fn at_rest(&self, t: f32) -> bool {
        let (n, p) = self.targets(t);
        (self.nectar - n).abs() <= self.max_nectar * REST_TOLERANCE
            && (self.pollen - p).abs() <= self.max_pollen * REST_TOLERANCE
    }
}

/// One tile of the map: only the facts every tile has.
///
/// Flowers deliberately live *outside* the tile, in [`World::flora`]. About one
/// tile in ten carries a patch, and the whole of Tasmania is 7.26M tiles, so an
/// inline `Option<FlowerPatch>` cost ~290 MB of empty options — an order of
/// magnitude more than the flowers themselves. Reach a tile's flowers through
/// [`World::flowers`] / [`World::flowers_mut`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tile {
    pub terrain: Terrain,
    pub elevation: f32,
    pub explored: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct World {
    pub w: i32,
    pub h: i32,
    pub tiles: Vec<Tile>,
    pub hive_pos: (i32, i32),
    /// World-gen seed, kept so the seasonal flora pass can deterministically
    /// re-pick each tile's staggered plant set the same way every year.
    #[serde(default)]
    pub seed: u32,
    /// Whether this is the real Tasmania map (picks region-specific flora)
    /// rather than the procedural island (one island-wide flora menu).
    #[serde(default)]
    pub on_tasmania: bool,
    /// Indices into `tiles` of every flowering site.
    ///
    /// Load-bearing, not merely an optimisation: both the monthly seasonal
    /// reseat and the regeneration step walk this index instead of the whole
    /// (multi-million-tile) grid, so a patch missing from it silently never
    /// regrows. World-gen fills it in; anything that hand-builds a [`World`] or
    /// adds flowers to a tile afterwards must call [`World::reindex_flora`].
    #[serde(default)]
    pub flora_sites: Vec<u32>,
    /// The flower patches themselves, **parallel to `flora_sites`**: `flora[n]`
    /// is the patch on tile `flora_sites[n]`.
    ///
    /// Sparse storage is what keeps the map affordable (see [`Tile`]). The slot
    /// is an `Option` because a site may outlive its patch: `flora_sites` is
    /// the save's positional key, so a site must keep its position even if it
    /// is left without flowers, or every later patch's saved level would be
    /// restored onto the wrong tile.
    #[serde(default)]
    pub(crate) flora: Vec<Option<FlowerPatch>>,
    /// Tile index -> position in `flora_sites`/`flora`, for looking a tile's
    /// flowers up by coordinate. Kept in step by the mutators on this type
    /// ([`World::set_flowers`], [`World::clear_flowers`]) and rebuilt wholesale
    /// by [`World::reindex_flora`]; it is serialised with the rest rather than
    /// skipped so a deserialised `World` can be used without a rebuild step.
    #[serde(default)]
    pub(crate) flora_at: HashMap<u32, u32>,
    /// The game-day the presented species were last reseated for; the seasonal
    /// swap only runs when this falls behind the clock.
    #[serde(default)]
    pub flora_day: Option<u64>,
    /// What each flowering site has growing on it, parallel to
    /// [`World::flora_sites`] — the mosaic the seasonal swap presents from.
    ///
    /// Derived purely from the seed and the map, so it is rebuilt rather than
    /// saved. It exists because the seasonal pass now runs every game-day
    /// rather than every month: working out a site's plants from scratch means
    /// a landmark-footprint search and a region lookup per site, and on the
    /// real island that is three-quarters of a million of them. Cached, the
    /// daily pass is two bloom evaluations per site.
    #[serde(skip)]
    pub(crate) flora_plan: Vec<TilePlants>,
    /// Tile indices of every patch currently away from its seasonal target and
    /// so still regenerating — the regrowth work queue.
    ///
    /// Regeneration walks this instead of the flowering-tile index, which on
    /// the real Tasmania map is ~740k patches the overwhelming majority of
    /// which are sitting at their ceiling with nothing to do. A patch joins
    /// when a forager takes from it ([`World::forage_mut`]) and drops out again
    /// the step it reaches its target, so the cost tracks what the bees are
    /// actually working rather than the size of the island.
    ///
    /// Derived state: rebuilt on load and whenever the targets move, never
    /// saved. Membership is mirrored by [`FlowerPatch::regrowing`] so a patch
    /// worked every step can't be queued twice.
    #[serde(skip)]
    pub active: Vec<u32>,
    /// Which rows of the map have changed in a way the view can see, and when.
    ///
    /// Derived state: never saved, and reconstructed on load (see
    /// [`RowEpochs`]) so every row reads as changed to any cache that outlives
    /// the world it was built from.
    #[serde(skip)]
    pub(crate) rows: RowEpochs,
}

/// A stamp per world row saying when its *appearance* last changed, so the
/// view's caches can re-derive the handful of rows that have moved instead of
/// the whole island on a timer.
///
/// The stamps come from one process-wide counter rather than a per-world one.
/// That is what makes a cache safe across a load: a restored `World` gets a
/// value no cache can already be holding, so everything it holds reads stale.
/// A per-world counter starting from zero would hand a fresh world the very
/// numbers a cache had recorded against the old one, and the map would quietly
/// stop updating until something else invalidated it.
#[derive(Clone, Debug)]
pub struct RowEpochs {
    /// The last stamp issued to this world. Also the stamp every row reads as
    /// while `rows` is still empty, so a world that has never been touched
    /// answers consistently.
    epoch: u64,
    /// One stamp per row, or empty before the first touch.
    rows: Vec<u64>,
}

impl Default for RowEpochs {
    fn default() -> Self {
        Self {
            epoch: next_epoch(),
            rows: Vec::new(),
        }
    }
}

/// Hand out the next never-before-used row stamp.
fn next_epoch() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A borrowed flower patch a forager is taking from, from
/// [`World::forage_mut`]. Behaves as a `&mut FlowerPatch`; on release it
/// compares what the patch now looks like against what it looked like when it
/// was borrowed, and stamps the row if the map's picture of it has changed.
pub struct ForageMut<'a> {
    world: &'a mut World,
    /// Position of the patch in [`World::flora`], resolved once so release
    /// costs no lookup.
    n: usize,
    y: i32,
    was: (Species, bool, bool),
}

impl ForageMut<'_> {
    fn patch(&self) -> &FlowerPatch {
        // The slot was checked to hold a patch before the guard was made, and
        // nothing but this guard can reach `flora` while it lives.
        self.world.flora[self.n]
            .as_ref()
            .expect("patch outlived guard")
    }
}

impl std::ops::Deref for ForageMut<'_> {
    type Target = FlowerPatch;
    fn deref(&self) -> &FlowerPatch {
        self.patch()
    }
}

impl std::ops::DerefMut for ForageMut<'_> {
    fn deref_mut(&mut self) -> &mut FlowerPatch {
        self.world.flora[self.n]
            .as_mut()
            .expect("patch outlived guard")
    }
}

impl Drop for ForageMut<'_> {
    fn drop(&mut self) {
        if self.patch().look() != self.was {
            let y = self.y;
            self.world.touch_row(y);
        }
    }
}
/// Which map a game is playing, and everything world-gen needs to rebuild it
/// from a seed. Saves store this (plus the seed and the fog-of-war overlay)
/// instead of the whole tile grid — the terrain and forage are regenerated
/// deterministically on load (see [`World::from_seed`] and `App::apply_snapshot`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum MapKind {
    /// The baked real map of Tasmania (the default).
    Tasmania,
    /// The old procedural noise island, at the given grid size.
    Procedural { w: i32, h: i32 },
}

/// Global scale on every patch's pollen capacity. Flowers offer far more nectar
/// than pollen, so pollen is the tighter forage bottleneck (matching how a
/// colony is usually nectar-rich but has to work for its protein).
const POLLEN_YIELD_SCALE: f32 = 0.6;
/// Fraction of a patch's *remaining deficit* closed each regeneration step
/// (every 25 ticks), scaled by daylight.
///
/// Regrowth relaxes toward the patch's current bloom ceiling rather than
/// climbing at a flat rate, so a patch under sustained foraging settles at the
/// level where regrowth balances the draw — the harder it is worked, the lower
/// it sits. A flat rate makes forage pressure bang-bang instead: any draw below
/// the rate leaves a patch essentially untouched, and any draw above it strips
/// the patch to bare and holds it there, with nothing in between. Site carrying
/// capacity needs to be a readable, graded property, because it is what makes
/// yard placement, crowding and competition between apiaries mean anything.
///
/// The rate sets how many colonies a site carries: at 0.1 a yard of eight
/// hives earns its keep, while sixteen in one yard (or yards packed at minimum
/// spacing) overgraze and need feeding to survive. At 0.03 a site carried only
/// one or two colonies.
const REGEN_FRAC: f32 = 0.1;
/// How close to its seasonal target a patch has to get before it counts as
/// arrived, as a fraction of its own capacity.
///
/// Regrowth is asymptotic, so without a tolerance a patch would stay on the
/// queue for hundreds of steps creeping from 99.9% to 99.99% of its ceiling —
/// invisible in play, and exactly the work the queue exists to avoid. Half a
/// percent of a patch's capacity is far below one bee's load.
const REST_TOLERANCE: f32 = 0.005;
/// How far from a starting hive site drinking water must be, in hexes at
/// `TAS_SCALE == 1` (the caller scales it), which is comfortably inside a
/// summer forager's round trip. Sites farther than this from water are only
/// chosen when the search turns up nothing better anywhere.
const WATER_REACH: i32 = 50;

impl World {
    /// When row `y` last changed in a way the map can see — fog lifting, a
    /// patch coming into or going out of blossom, the ground itself changing.
    /// A view cache keeps the stamp it last read per row and re-derives only
    /// the rows whose stamp has moved; the value itself means nothing beyond
    /// "different from before".
    pub fn row_epoch(&self, y: i32) -> u64 {
        match self.rows.rows.get(y.max(0) as usize) {
            Some(&e) => e,
            // Before the first touch every row is at the world's own stamp,
            // which is already unlike anything an older cache holds.
            None => self.rows.epoch,
        }
    }

    /// Record that row `y` now looks different. Cheap enough to call on any
    /// suspicion, but callers should only call it when the map's *appearance*
    /// has really changed: a patch's nectar moving without crossing the
    /// threshold that makes it read as in blossom changes nothing on screen,
    /// and stamping it would put the old whole-map rebuild back by another
    /// route.
    pub fn touch_row(&mut self, y: i32) {
        if y < 0 || y >= self.h {
            return;
        }
        if self.rows.rows.len() != self.h.max(0) as usize {
            // Materialise at the stamp readers have already been told, so
            // filling the table in is not itself a change.
            self.rows.rows = vec![self.rows.epoch; self.h.max(0) as usize];
        }
        self.rows.epoch = next_epoch();
        self.rows.rows[y as usize] = self.rows.epoch;
    }

    /// Mark the whole map as changed, for the wholesale moves no single row
    /// owns.
    pub fn touch_all_rows(&mut self) {
        self.rows.epoch = next_epoch();
        self.rows.rows = vec![self.rows.epoch; self.h.max(0) as usize];
    }

    pub fn idx(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            None
        } else {
            Some((y * self.w + x) as usize)
        }
    }

    pub fn get(&self, x: i32, y: i32) -> Option<&Tile> {
        self.idx(x, y).map(|i| &self.tiles[i])
    }

    /// Nearest water tile to `from` (used to route the hive's water crew).
    /// Water sources are static, and callers — hive placement and relocation —
    /// cache the result. Distance is measured in world space — what a bee
    /// actually flies over the hex grid — rather than in raw storage
    /// coordinates.
    ///
    /// The search walks square rings outward from `from` rather than the whole
    /// grid, and stops as soon as the ring it is about to read cannot hold
    /// anything closer than the best tile already found. Water is never far on
    /// this island (99.8% of Tasmanian land is within 50 tiles of it, the worst
    /// tile 77), so that reads a few thousand tiles instead of all 7.26M. With
    /// no water on the map at all the rings grow to cover it and the cost falls
    /// back to the old full scan, which is the only case that needs one.
    pub fn nearest_water(&self, from: (i32, i32)) -> Option<(i32, i32)> {
        let origin = hex::center(from.0, from.1);
        let mut best: Option<((i32, i32), f32)> = None;
        // Rings are read nearest-first, not in row-major order, so the
        // row-major tie-break the old whole-grid scan got for free — first
        // tile wins — is spelled out: on an exact tie keep the lower index.
        let key = |p: (i32, i32)| p.1 as i64 * self.w as i64 + p.0 as i64;
        let consider = |x: i32, y: i32, best: &mut Option<((i32, i32), f32)>| {
            if self
                .get(x, y)
                .map(|t| t.terrain == Terrain::Water)
                .unwrap_or(false)
            {
                let d = origin.dist(hex::center(x, y));
                if best.is_none_or(|(bp, bd)| d < bd || (d == bd && key((x, y)) < key(bp))) {
                    *best = Some(((x, y), d));
                }
            }
        };
        let far = (from.0.max(self.w - 1 - from.0)).max(from.1.max(self.h - 1 - from.1));
        for r in 0..=far.max(0) {
            // A tile on ring `r` is at least `r` columns or `r` rows away.
            // Columns step `COL_STEP` apart; rows step a full 1.0, less the
            // half-row the odd-column stagger can give back. The ring is read
            // when it could still *tie* the best, so the tie-break above is the
            // only thing deciding between equals.
            if let Some((_, bd)) = best {
                let bound = (r as f32 * hex::COL_STEP).min((r as f32 - 0.5).max(0.0));
                if bound > bd {
                    break;
                }
            }
            let (x0, x1) = (from.0 - r, from.0 + r);
            let (y0, y1) = (from.1 - r, from.1 + r);
            if r == 0 {
                consider(from.0, from.1, &mut best);
                continue;
            }
            for x in x0..=x1 {
                consider(x, y0, &mut best);
                consider(x, y1, &mut best);
            }
            for y in (y0 + 1)..y1 {
                consider(x0, y, &mut best);
                consider(x1, y, &mut best);
            }
        }
        best.map(|(p, _)| p)
    }

    pub fn get_mut(&mut self, x: i32, y: i32) -> Option<&mut Tile> {
        self.idx(x, y).map(move |i| &mut self.tiles[i])
    }

    /// The flower patch on tile `(x, y)`, if it has one.
    pub fn flowers(&self, x: i32, y: i32) -> Option<&FlowerPatch> {
        let i = self.idx(x, y)?;
        self.flowers_at(i as u32)
    }

    /// As [`World::flowers`], mutably. Note this does *not* put the patch on
    /// the regrowth queue: taking forage from a patch goes through
    /// [`World::forage_mut`], which does. It does stamp the row if the change
    /// is one the map can see — see [`ForageMut`].
    pub fn flowers_mut(&mut self, x: i32, y: i32) -> Option<ForageMut<'_>> {
        let i = self.idx(x, y)? as u32;
        self.watched(i, y)
    }

    /// Borrow the patch on tile index `i`, on row `y`, under the watch that
    /// stamps the row if the patch ends up looking different.
    fn watched(&mut self, i: u32, y: i32) -> Option<ForageMut<'_>> {
        let n = *self.flora_at.get(&i)? as usize;
        let was = self.flora.get(n)?.as_ref()?.look();
        Some(ForageMut {
            world: self,
            n,
            y,
            was,
        })
    }

    /// The patch on tile index `i`. The flora passes already hold tile indices
    /// and use this rather than paying for coordinate arithmetic.
    pub fn flowers_at(&self, i: u32) -> Option<&FlowerPatch> {
        let n = *self.flora_at.get(&i)?;
        self.flora.get(n as usize)?.as_ref()
    }

    /// The patch on tile index `i`, mutably and *unwatched*: a change made
    /// through this one does not stamp the tile's row, so it is for the flora
    /// passes in this module, which compare each patch themselves and stamp in
    /// a batch. Everything else should go through [`World::flowers_mut`] or
    /// [`World::forage_mut`].
    pub(crate) fn flowers_at_mut(&mut self, i: u32) -> Option<&mut FlowerPatch> {
        let n = *self.flora_at.get(&i)?;
        self.flora.get_mut(n as usize)?.as_mut()
    }

    /// The `n`th flowering site: its tile index and its patch (if the site
    /// still carries one). `n` is the position saves key forage levels by.
    pub fn site(&self, n: usize) -> Option<(u32, Option<&FlowerPatch>)> {
        let i = *self.flora_sites.get(n)?;
        Some((i, self.flora[n].as_ref()))
    }

    /// Every flowering site's patch, in `flora_sites` order — the order saves
    /// store forage levels in.
    pub fn flora_slots(&self) -> &[Option<FlowerPatch>] {
        &self.flora
    }

    pub fn flora_slots_mut(&mut self) -> &mut [Option<FlowerPatch>] {
        &mut self.flora
    }

    /// Put a patch on tile `(x, y)`, registering it as a flowering site.
    ///
    /// `flora_sites` stays sorted by tile index and `flora` stays parallel to
    /// it, so world-gen's ascending order (which saves depend on) is preserved
    /// however a patch is added afterwards. Mostly for tests and tools;
    /// world-gen fills both vectors directly as it walks the grid.
    pub fn set_flowers(&mut self, x: i32, y: i32, patch: FlowerPatch) {
        let Some(i) = self.idx(x, y).map(|i| i as u32) else {
            return;
        };
        match self.flora_sites.binary_search(&i) {
            Ok(n) => self.flora[n] = Some(patch),
            Err(n) => {
                self.flora_sites.insert(n, i);
                self.flora.insert(n, Some(patch));
                self.reindex_flora();
            }
        }
        self.touch_row(y);
    }

    /// Take the flowers off tile `(x, y)`, dropping it from the flowering-site
    /// index entirely. For tests and tools that need bare ground; the seasonal
    /// passes never remove a site.
    pub fn clear_flowers(&mut self, x: i32, y: i32) {
        let Some(i) = self.idx(x, y).map(|i| i as u32) else {
            return;
        };
        if let Ok(n) = self.flora_sites.binary_search(&i) {
            self.flora_sites.remove(n);
            self.flora.remove(n);
            self.reindex_flora();
            self.touch_row(y);
        }
    }

    /// Strip every flower from the map. For tests that want a bare landscape
    /// to put their own fixture patches on.
    pub fn clear_all_flowers(&mut self) {
        self.flora_sites.clear();
        self.flora.clear();
        self.flora_at.clear();
        self.active.clear();
        self.touch_all_rows();
    }

    /// Reveal a tile. Returns Some((x,y)) if this call *newly* explored a tile
    /// that carries flowers, so the caller can register it as a known forage
    /// source.
    pub fn reveal(&mut self, x: i32, y: i32) -> Option<(i32, i32)> {
        if let Some(i) = self.idx(x, y)
            && !self.tiles[i].explored
        {
            self.tiles[i].explored = true;
            self.touch_row(y);
            if self.flowers_at(i as u32).is_some() {
                return Some((x, y));
            }
        }
        None
    }

    /// Regenerate flower resources. Called every tick, doing real work only on a
    /// coarse schedule and then only on patches that actually have regrowth
    /// owing: each grows toward (or, out of season, decays back to) the fraction
    /// of its capacity that its species is currently in bloom.
    ///
    /// The work queue drains itself — a patch that reaches its target this step
    /// drops out, and one that hasn't stays in for next time — so an island
    /// nobody is foraging costs nothing at all, while a yard under heavy
    /// foraging keeps exactly its own patches ticking over.
    pub fn regenerate(&mut self, clock: &Clock) {
        if !clock.tick.is_multiple_of(25) {
            return;
        }
        let day = clock.total_days();
        // Once the game-day rolls over, re-pick which of each flowering tile's
        // plants is on show, so a field can flower with a different blossom
        // each season (and sit bare when none of its plants are in season).
        // Every patch's target moves with it, so that pass also refills the
        // work queue.
        self.settle_flora(day);
        let t = day_coord(day);

        let daylight = 0.3 + 0.7 * clock.light();
        let step = REGEN_FRAC * daylight;
        // Compact in place: survivors are written back to the front of the
        // queue and the tail is dropped, so draining costs no allocation.
        let mut keep = 0;
        let mut flipped: Vec<i32> = Vec::new();
        for slot in 0..self.active.len() {
            let i = self.active[slot];
            let still_regrowing = match self.flowers_at_mut(i) {
                Some(f) => {
                    let was = f.look();
                    let (want_n, want_p) = f.targets(t);
                    f.nectar = relax(f.nectar, want_n, step);
                    f.pollen = relax(f.pollen, want_p, step);
                    let resting = f.at_rest(t);
                    if resting {
                        // Snap onto the ceiling so a rested patch reads exactly
                        // at its target rather than a hair under it.
                        f.nectar = want_n;
                        f.pollen = want_p;
                    }
                    f.regrowing = !resting;
                    // Regrowth crossing the threshold where a worked-out patch
                    // starts offering forage again is one of the few ways the
                    // map's look changes between seasons.
                    if f.look() != was {
                        flipped.push(i as i32 / self.w);
                    }
                    !resting
                }
                None => false,
            };
            if still_regrowing {
                self.active[keep] = i;
                keep += 1;
            }
        }
        self.active.truncate(keep);
        for y in flipped {
            self.touch_row(y);
        }
    }

    /// Queue every flowering patch unconditionally, for callers with no month in
    /// hand — world-gen, and rebuilding the flora index. Patches are laid down
    /// part-stocked, so they genuinely all have regrowth owing; the first few
    /// regeneration steps settle whatever turns out not to.
    pub fn queue_all_flora(&mut self) {
        let (sites, flora, active) = (&self.flora_sites, &mut self.flora, &mut self.active);
        active.clear();
        for (n, &i) in sites.iter().enumerate() {
            if let Some(f) = flora[n].as_mut() {
                f.regrowing = true;
                active.push(i);
            }
        }
    }

    /// Carry each patch's *depletion* across a move of the calendar.
    ///
    /// A patch's level is really two things multiplied: the seasonal ceiling its
    /// species offers now, and how far bees have drawn it down below that. Only
    /// the second is a recovery process. When the calendar moves the ceiling,
    /// rescaling the level keeps the draw-down intact while tracking the season
    /// exactly — so an unworked patch lands precisely on its new ceiling and
    /// has nothing to regrow.
    ///
    /// Without this, every patch on the island would be off its target every
    /// time the calendar moved and the regrowth queue would spend most of the
    /// year full, which defeats the point of having one.
    fn reflow_patch(f: &mut FlowerPatch, from: f32, to: f32) {
        let (was, now) = (f.species.bloom_at(from), f.species.bloom_at(to));
        // A patch that wasn't blooming has no draw-down to carry, so it
        // simply takes up its new ceiling.
        let share = |level: f32, was: f32| {
            if was > 0.0 {
                (level / was).clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        f.nectar = f.max_nectar * now * share(f.nectar, f.max_nectar * was);
        f.pollen = f.max_pollen * now * share(f.pollen, f.max_pollen * was);
    }

    /// Put every flowering patch that has work to do back on the regrowth
    /// queue, for the ceilings at calendar position `t`. Needed whenever the
    /// targets move out from under the stored levels — most of all when a save
    /// is restored, which puts levels back without any of the machinery that
    /// normally keeps the queue honest.
    ///
    /// Patches already sitting at the new ceiling are left off: a species out
    /// of bloom either side of the boundary, or whose bloom barely moved, has
    /// nothing to do and shouldn't be paid for.
    pub fn wake_all_flora(&mut self, t: f32) {
        self.active.clear();
        let (sites, flora, active) = (&self.flora_sites, &mut self.flora, &mut self.active);
        for (n, &i) in sites.iter().enumerate() {
            if let Some(f) = flora[n].as_mut() {
                f.regrowing = !f.at_rest(t);
                if f.regrowing {
                    active.push(i);
                }
            }
        }
    }

    /// Hand back a mutable handle on this tile's flowers, queueing the patch for
    /// regrowth. This is the route by which forage *leaves* a tile, so taking
    /// from a patch is exactly what wakes it up.
    ///
    /// The handle is a guard rather than a plain reference so that a draw-down
    /// which strips the patch below the level at which it reads as in blossom
    /// stamps the row on the way out — whatever the caller did with it. Every
    /// forager's take goes through here, so there is no second place to
    /// remember.
    pub fn forage_mut(&mut self, x: i32, y: i32) -> Option<ForageMut<'_>> {
        let idx = self.idx(x, y)? as u32;
        let fresh = self.flowers_at(idx).is_some_and(|f| !f.regrowing);
        if fresh {
            self.active.push(idx);
            if let Some(f) = self.flowers_at_mut(idx) {
                f.regrowing = true;
            }
        }
        self.watched(idx, y)
    }

    /// Rebuild the tile-index → site-position map from [`World::flora_sites`],
    /// and put every patch back on the regrowth queue.
    ///
    /// Neither `flora_sites` nor `flora` is reordered or resized here: their
    /// order *is* the save format's key for forage levels. This is for callers
    /// that assemble a `World` by hand or change which tiles carry a patch.
    pub fn reindex_flora(&mut self) {
        self.flora.resize(self.flora_sites.len(), None);
        self.flora_at = self
            .flora_sites
            .iter()
            .enumerate()
            .map(|(n, &i)| (i, n as u32))
            .collect();
        // Which tiles carry a patch has changed, so the cached mosaic no
        // longer lines up with the index; `settle_flora` rebuilds it.
        self.flora_plan.clear();
        self.queue_all_flora();
    }

    /// What is growing on the tile at grid index `i`. Pulled out of
    /// [`World::plan_flora`] so the hive search can ask about a few thousand
    /// tiles without planting the whole island first.
    ///
    /// `landmarks` must be [`landmark_sites`] on Tasmania and empty elsewhere;
    /// it is passed in because resolving the footprints is far dearer than the
    /// lookup itself.
    fn site_plants(&self, landmarks: &[LandmarkSite], i: u32) -> TilePlants {
        let (x, y) = (i as i32 % self.w, i as i32 / self.w);
        let want_tree = matches!(self.tiles[i as usize].terrain, Terrain::Forest);
        let tile_seed = tile_flora_seed(self.seed, i);
        // A landmark's crop is what is planted there: it stays put all year and
        // stands bare out of season, as a real orchard does.
        if let Some(crop) =
            landmark_plot(landmarks, self.seed, (x, y), tile_seed).and_then(|plot| plot.crop)
        {
            return TilePlants {
                primary: crop,
                secondary: None,
            };
        }
        let menu = if self.on_tasmania {
            region_flora(region_of(x, y))
        } else {
            procedural_flora()
        };
        tile_plants(menu, tile_seed, want_tree).unwrap_or(TilePlants {
            primary: Species::Wildflower,
            secondary: None,
        })
    }

    /// Work out what each flowering site has growing on it and cache it in
    /// [`World::flora_plan`] (see there for why), unless that is already in
    /// step with the flowering index.
    fn plan_flora(&mut self) {
        if self.flora_plan.len() == self.flora_sites.len() {
            return;
        }
        // Resolve the landmark footprints once, exactly as world-gen does, so a
        // locality's signature crops survive the seasonal swap.
        let landmarks = if self.on_tasmania {
            landmark_sites()
        } else {
            Vec::new()
        };
        let plan: Vec<TilePlants> = self
            .flora_sites
            .iter()
            .map(|&i| self.site_plants(&landmarks, i))
            .collect();
        self.flora_plan = plan;
    }

    /// Bring the presented flora up to date for game-day `day` without waiting
    /// for a regeneration step to notice. A freshly rebuilt world has never
    /// reseated (`flora_day` is `None`), so a save restored into mid-summer
    /// would otherwise be holding spring's species until the next tick — and
    /// the reseat resets patch levels, which would clobber restored forage
    /// stocks. Loading calls this *before* putting the saved levels back.
    ///
    /// This is one pass over the flowering index doing three things at once:
    /// carrying each patch's draw-down onto the new ceiling, swapping it to
    /// whichever of its plants is most in bloom, and re-queueing it if it has
    /// regrowth owing. It used to be three passes over three-quarters of a
    /// million sites, which was affordable twelve times a year and is not
    /// affordable every day.
    ///
    /// The tile's flower *density* (coverage) survives a species swap — only
    /// the species, capacities and colour change — so a rich field stays a
    /// rich field year-round.
    pub fn settle_flora(&mut self, day: u64) {
        if self.flora_day == Some(day) {
            return;
        }
        let to = day_coord(day);
        let from = self.flora_day.map(day_coord);
        self.flora_day = Some(day);
        if self.flora_sites.is_empty() {
            return;
        }
        self.plan_flora();

        let seed = self.seed;
        let w = self.w;
        let mut flipped: Vec<i32> = Vec::new();
        let (sites, flora, plan, active) = (
            &self.flora_sites,
            &mut self.flora,
            &self.flora_plan,
            &mut self.active,
        );
        active.clear();
        for (n, &i) in sites.iter().enumerate() {
            let Some(f) = flora[n].as_mut() else {
                continue;
            };
            let was = f.look();
            // Carry the draw-down onto the new ceiling before anything else,
            // so only genuinely-foraged patches need regrowing.
            if let Some(from) = from {
                Self::reflow_patch(f, from, to);
            }
            let sp = plan[n].presented(to);
            if f.species != sp {
                reseat_patch(f, seed, i, sp, to);
            }
            f.regrowing = !f.at_rest(to);
            if f.regrowing {
                active.push(i);
            }
            // A change of crop repaints the tile, and the day's move of the
            // ceilings can carry a patch over (or under) the level at which it
            // reads as having forage on offer.
            if f.look() != was {
                flipped.push(i as i32 / w);
            }
        }
        for y in flipped {
            self.touch_row(y);
        }
    }

    pub fn generate(w: i32, h: i32, seed: u32, rng: &mut impl Rng) -> World {
        Self::build(w, h, seed, rng, None, None, (w / 2, h / 2))
    }

    /// Rebuild a world purely from its seed + [`MapKind`], reproducing exactly
    /// the terrain and forage that `App::with_seed` first generated (world-gen
    /// is the first consumer of a `seed`-seeded RNG, so a fresh one replays the
    /// same draws). This is how a save restores the map without storing the tile
    /// grid — only the seed, the map kind and the fog-of-war overlay are saved.
    pub fn from_seed(seed: u32, map: MapKind) -> World {
        let mut rng = StdRng::seed_from_u64(seed as u64);
        match map {
            MapKind::Tasmania => World::tasmania(seed, &mut rng),
            MapKind::Procedural { w, h } => World::generate(w, h, seed, &mut rng),
        }
    }

    /// Build the real map of Tasmania: the baked land mask decides sea vs land,
    /// and the usual elevation/moisture/bloom noise dresses the land tiles with
    /// terrain and blossom. Ocean tiles are always [`Terrain::Water`], so the
    /// island sits in a real sea the coastal foragers can draw water from. The
    /// starter colony is seeded in the apple country around Spreyton on the
    /// north coast (design §11.3).
    pub fn tasmania(seed: u32, rng: &mut impl Rng) -> World {
        use super::tasmania::{TAS_COLS, TAS_ROWS, land_mask, tile_of_lonlat, water_mask};
        let land = land_mask();
        let water = water_mask();
        let start = tile_of_lonlat(146.32, -41.25); // Spreyton
        Self::build(
            TAS_COLS,
            TAS_ROWS,
            seed,
            rng,
            Some(&land),
            Some(&water),
            start,
        )
    }

    /// Shared world builder. With `land = None` the whole grid is terrain
    /// (procedural island: low elevation carves lakes/rivers). With a land mask
    /// supplied, off-mask tiles are forced to open water and on-mask tiles are
    /// always dry land, giving the baked Tasmania coastline; `water` (inland
    /// rivers + lakes, on-land tiles) is then overpainted as open water. `start`
    /// is the tile the hive-placement search fans out from.
    fn build(
        w: i32,
        h: i32,
        seed: u32,
        rng: &mut impl Rng,
        land: Option<&[bool]>,
        water: Option<&[bool]>,
        start: (i32, i32),
    ) -> World {
        let mut elev_fbm = Fbm::<Perlin>::new(seed);
        elev_fbm.octaves = 4;
        elev_fbm.frequency = 1.0;
        let mut moist_fbm = Fbm::<Perlin>::new(seed.wrapping_add(1000));
        moist_fbm.octaves = 3;
        // Low-frequency "bloom" field: flowers only grow where this rises above
        // a threshold, so blossoms cluster into meadow fields separated by
        // barren stretches. Foragers must fly out to reach a flowering field
        // rather than finding nectar right on the hive's doorstep.
        let mut bloom_fbm = Fbm::<Perlin>::new(seed.wrapping_add(2000));
        bloom_fbm.octaves = 2;

        let escale = 0.045_f64;
        let mscale = 0.06_f64;
        let bscale = 0.018_f64;
        let mut tiles = Vec::with_capacity((w * h) as usize);
        let mut flora_sites: Vec<u32> = Vec::new();
        let mut flora: Vec<Option<FlowerPatch>> = Vec::new();

        // On the real Tasmania map, place each named locality on the grid so
        // world-gen can plant Spreyton's orchards, Bridestowe's lavender, and so
        // on. Empty on the procedural island.
        let on_tasmania = land.is_some();
        let landmarks = if on_tasmania {
            landmark_sites()
        } else {
            Vec::new()
        };

        // Pass 1 (parallel, positional): everything that is a pure function of a
        // tile's coordinates — the three FBM noise fields, terrain, and what (if
        // anything) a named landmark plants on the tile. This is the bulk of
        // world-gen (≈9 Perlin evals per land tile) and it holds no RNG state,
        // so rayon fans it across cores. Ocean tiles off the land mask keep the
        // fast path (no noise lookups at all). The collected order is preserved.
        let (elev, moist, bloomf, lms) = (&elev_fbm, &moist_fbm, &bloom_fbm, &landmarks);
        let plans: Vec<TilePlan> = (0..(w * h))
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let idx = i as usize;
                let is_land = land.map(|m| m[idx]);
                if is_land == Some(false) {
                    return TilePlan {
                        terrain: Terrain::Water,
                        elevation: 0.0,
                        bloom: 0.0,
                        landmark: None,
                    };
                }
                let is_water = water.map(|m| m[idx]).unwrap_or(false);
                let e_raw = elev.get([x as f64 * escale, y as f64 * escale]);
                let m_raw = moist.get([x as f64 * mscale, y as f64 * mscale]);
                let b_raw = bloomf.get([x as f64 * bscale, y as f64 * bscale]);
                // Map noise from ~[-1,1] to [0,1].
                let e = ((e_raw + 1.0) * 0.5).clamp(0.0, 1.0) as f32;
                let m = ((m_raw + 1.0) * 0.5).clamp(0.0, 1.0) as f32;
                let bloom = ((b_raw + 1.0) * 0.5).clamp(0.0, 1.0) as f32;
                let terrain = if is_land.is_none() && e < 0.30 {
                    // Procedural island only: low ground floods into lakes/rivers.
                    Terrain::Water
                } else if e > 0.80 {
                    Terrain::Hill
                } else if m > 0.62 {
                    Terrain::Forest
                } else if m > 0.42 {
                    Terrain::Meadow
                } else {
                    Terrain::Grass
                };
                // Baked inland fresh water (river/lake mask) sits on land tiles;
                // paint it open water so the Tamar, Derwent and the western
                // lakes read on the map.
                let terrain = if is_water { Terrain::Water } else { terrain };
                let landmark = landmark_plot(lms, seed, (x, y), tile_flora_seed(seed, i as u32));
                TilePlan {
                    terrain,
                    elevation: e,
                    bloom,
                    landmark,
                }
            })
            .collect();

        // Pass 2 (sequential): dress each tile with forage, drawing from `rng`.
        // Walking the tiles in order reproduces exactly the RNG draw sequence of
        // the old single loop, so the generated map is byte-for-byte identical
        // (and existing saves/tests keep working) — only the expensive noise
        // work above was parallelised. Water tiles never bloom and draw nothing.
        for (i, plan) in plans.iter().enumerate() {
            let terrain = plan.terrain;
            let (x, y) = (i as i32 % w, i as i32 / w);
            let menu = || {
                if on_tasmania {
                    region_flora(region_of(x, y))
                } else {
                    procedural_flora()
                }
            };
            // A landmark's crop takes the place of whatever the regional mix
            // would have grown. Every branch still makes the same RNG draws
            // whatever the species, so the rest of the map is unaffected.
            let crop = plan.landmark.and_then(|plot| plot.crop);
            let flowers = if matches!(terrain, Terrain::Water) {
                None
            } else if plan.landmark.is_some_and(|plot| plot.dense) {
                // Densely planted: thick and reliable, and allowed to bloom even
                // on plain grass so the locality reads clearly. A break between
                // orchard blocks is planted as thickly with the regional mix.
                if rng.random::<f32>() < 0.85 {
                    let sp = crop.unwrap_or_else(|| {
                        let mut state = tile_flora_seed(seed, i as u32);
                        let want_tree = matches!(terrain, Terrain::Forest);
                        pick_species_form(menu(), frac(&mut state), want_tree)
                    });
                    Some(make_patch(rng, sp, 0.45, 0.9))
                } else {
                    None
                }
            } else {
                match terrain {
                    Terrain::Meadow if plan.bloom > 0.50 => {
                        let strength = ((plan.bloom - 0.50) / 0.50).clamp(0.0, 1.0);
                        let roll = rng.random::<f32>();
                        let sp = crop.unwrap_or_else(|| pick_species_form(menu(), roll, false));
                        Some(make_patch(
                            rng,
                            sp,
                            0.25 + 0.25 * strength,
                            0.4 + 0.5 * strength,
                        ))
                    }
                    Terrain::Forest if plan.bloom > 0.58 && rng.random::<f32>() < 0.6 => {
                        let roll = rng.random::<f32>();
                        let sp = crop.unwrap_or_else(|| pick_species_form(menu(), roll, true));
                        Some(make_patch(rng, sp, 0.1, 0.4))
                    }
                    _ => None,
                }
            };
            if let Some(f) = flowers {
                flora_sites.push(i as u32);
                flora.push(Some(f));
            }
            tiles.push(Tile {
                terrain,
                elevation: plan.elevation,
                explored: false,
            });
        }

        let flora_at = flora_sites
            .iter()
            .enumerate()
            .map(|(n, &i)| (i, n as u32))
            .collect();
        let mut world = World {
            w,
            h,
            tiles,
            hive_pos: (w / 2, h / 2),
            seed,
            on_tasmania,
            flora_sites,
            flora,
            flora_at,
            flora_day: None,
            flora_plan: Vec::new(),
            active: Vec::new(),
            rows: Default::default(),
        };
        world.place_hive(start);
        // Patches are laid down part-stocked, so they all start with regrowth
        // owing and belong on the queue.
        world.queue_all_flora();
        world
    }

    /// Find a pleasant spot near `center` for the hive and clear the fog
    /// around it so the player starts with a small known area. The spot is
    /// chosen to have at least some flowering fields within foraging reach so a
    /// fresh colony isn't stranded in a barren stretch.
    fn place_hive(&mut self, center: (i32, i32)) {
        let (cx, cy) = center;
        let (w, h) = (self.w, self.h);
        // The season-coverage probe below needs to know what is planted on a
        // few thousand tiles. Planting the whole island up front to answer that
        // would cost more than the rest of world-gen, so the footprints are
        // resolved once here and the plants worked out tile by tile.
        let landmarks = if self.on_tasmania {
            landmark_sites()
        } else {
            Vec::new()
        };
        // Row-wise prefix sums of "does this tile have flowers?", so a circular
        // forage count becomes O(radius) (one span per row) instead of O(r^2)
        // per candidate. On the real Tasmania coast the hive search can probe
        // many barren tiles, and this is what dominated world-gen there.
        let stride = (w + 1) as usize;
        let mut psum = vec![0i32; stride * h as usize];
        for (n, &i) in self.flora_sites.iter().enumerate() {
            if self.flora[n].is_some() {
                let (x, y) = (i as i32 % w, i as i32 / w);
                psum[y as usize * stride + x as usize + 1] = 1;
            }
        }
        for y in 0..h {
            let base = y as usize * stride;
            for x in 0..w {
                psum[base + x as usize + 1] += psum[base + x as usize];
            }
        }
        // Count flowering tiles within a world-space disc of radius `r` around
        // (x, y). Columns sit `hex::COL_STEP` apart, so a disc spans fewer
        // columns than rows; the half-hex stagger of odd columns is ignored here
        // (it shifts a cell by at most half a step, which cannot move it in or
        // out of a forage neighbourhood in any way that matters) so the count
        // stays a per-row span lookup rather than a per-cell test.
        let flowers_within = |x: i32, y: i32, r: i32| -> usize {
            let mut n = 0i32;
            let r = r as f32;
            let dy_max = r.floor() as i32;
            for dy in -dy_max..=dy_max {
                let yy = y + dy;
                if yy < 0 || yy >= h {
                    continue;
                }
                let half = (r * r - (dy * dy) as f32).max(0.0).sqrt();
                let dxmax = (half / hex::COL_STEP).floor() as i32;
                let xa = x - dxmax;
                let xb = x + dxmax;
                if xb < 0 || xa >= w {
                    continue;
                }
                let xa = xa.max(0);
                let xb = xb.min(w - 1);
                let base = yy as usize * stride;
                n += psum[base + xb as usize + 1] - psum[base + xa as usize];
            }
            n as usize
        };

        // How many months of the year the flora around a candidate can actually
        // feed a colony. Raw flower count alone is a trap: the richest tile in
        // the district is usually deep inside a single-crop landmark (Spreyton's
        // apple blossom, Bridestowe's lavender), which is spectacular for its
        // three weeks and barren for the other eleven months. A slightly thinner
        // but mixed neighbourhood keeps bees fed across the season.
        /// The ring a colony really works hard, in hexes — about two
        /// kilometres at this map scale.
        const FORAGE_RADIUS: i32 = 12;
        let bloom_months = |x: i32, y: i32| -> usize {
            let mut per_month = [0.0f32; 12];
            for (tx, ty) in hex::disc(x, y, FORAGE_RADIUS) {
                let Some(t) = self.idx(tx, ty) else { continue };
                let Some(&n) = self.flora_at.get(&(t as u32)) else {
                    continue;
                };
                let Some(f) = self.flora[n as usize].as_ref() else {
                    continue;
                };
                let plants = self.site_plants(&landmarks, t as u32);
                for (m, slot) in per_month.iter_mut().enumerate() {
                    let month = Month::from_index(m as u64);
                    let open = plants
                        .primary
                        .bloom(month)
                        .max(plants.secondary.map_or(0.0, |s| s.bloom(month)));
                    *slot += open * f.density;
                }
            }
            let peak = per_month.iter().copied().fold(0.0f32, f32::max);
            if peak <= 0.0 {
                return 0;
            }
            per_month.iter().filter(|&&v| v >= peak * 0.15).count()
        };

        let mut best: Vec<(i64, bool, i32, i32)> = Vec::new();
        let mut fallback: Option<(i32, i32)> = None;
        let mut found: Option<i32> = None;
        /// How much further out the hive search keeps looking after it first
        /// finds a usable site, in hexes — about four kilometres.
        const SEARCH_MARGIN: i32 = 24;
        // Search outward in bands and stop at the first band that yields a
        // usable site. Scoring a whole window instead would let a rich meadow
        // far away outbid a good local one and drag the yard off the requested
        // locality (or onto the map edge, where half the forage radius is
        // off-grid).
        let span = self.w.max(self.h);
        let mut r = 0i32;
        while r < span {
            let outer = (r + 8).min(span);
            for dy in -outer..=outer {
                for dx in -outer..=outer {
                    // Only the fresh band; inner tiles were scored already.
                    if dx.abs() <= r && dy.abs() <= r {
                        continue;
                    }
                    let (x, y) = (cx + dx, cy + dy);
                    let Some(t) = self.get(x, y) else { continue };
                    if !matches!(t.terrain, Terrain::Grass | Terrain::Meadow) {
                        continue;
                    }
                    if fallback.is_none() {
                        fallback = Some((x, y));
                    }
                    let near = flowers_within(x, y, 10) as i64;
                    let mid = flowers_within(x, y, 20) as i64;
                    let far = flowers_within(x, y, 30) as i64;
                    if far < 12 {
                        continue;
                    }
                    // The rings a forager can work cheaply carry most of the
                    // weight: near forage is what a young colony lives on.
                    let score = near * 8 + mid * 3 + far;
                    // Blossom literally against the hive wall is the one thing
                    // ruled out — a short barren doorstep keeps the yard from
                    // standing in the middle of a meadow, and makes foragers
                    // visibly fly out to work. Anything past that competes on
                    // score.
                    let doorstep_clear = flowers_within(x, y, 3) == 0;
                    best.push((score, doorstep_clear, x, y));
                }
            }
            if !best.is_empty() {
                // Don't settle on the first band that happens to have anything
                // in it. The starter yard sits in the middle of Spreyton's
                // apples, and an eight-hex window is barely a kilometre: every
                // candidate in it is the same orchard. Carrying on for a couple
                // more bands widens the district enough for the season-coverage
                // ranking below to have a real choice, while still keeping the
                // yard within walking distance of where the player was sent.
                found.get_or_insert(outer);
            }
            if found.is_some_and(|f| outer >= f + SEARCH_MARGIN) {
                break;
            }
            r = outer;
        }
        // Is there drinking water within a working flight? A colony needs water
        // as surely as it needs nectar — to cool the hive and to dilute stores —
        // and the fetch is measured in hexes like every other flight, so a site
        // in the middle of dry highland country can leave foragers unable to
        // reach a drop of it. Bounded to a disc rather than the whole grid, so
        // this stays cheap enough to run over the shortlist.
        let water_in_reach = |x: i32, y: i32| -> bool {
            hex::disc(x, y, WATER_REACH * TAS_SCALE)
                .into_iter()
                .any(|(tx, ty)| {
                    self.get(tx, ty)
                        .map(|t| t.terrain == Terrain::Water)
                        .unwrap_or(false)
                })
        };
        // Re-rank only the strongest handful by season coverage, since scanning
        // a species histogram per candidate is far dearer than a flower count.
        // Water beats forage: the richest meadow is no use to a colony that
        // cannot drink, so a site within reach of water outranks every site
        // that isn't, and the flower score only settles the order within each
        // group.
        let pick = |mut v: Vec<(i64, bool, i32, i32)>| -> Option<(i32, i32)> {
            if v.is_empty() {
                return None;
            }
            v.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
            // Thin the shortlist out across the district before the dearer
            // season-coverage pass. Taking the top candidates by flower count
            // alone hands back a cluster of near-identical tiles in whichever
            // corner is densest — inside Spreyton's orchard, that is two
            // hundred views of the same apple block. Insisting the shortlist
            // is spread out means the ranking below gets a real choice of
            // neighbourhoods for the same cost.
            const SHORTLIST: usize = 128;
            const SPREAD: i32 = 7;
            let mut spread: Vec<(i64, bool, i32, i32)> = Vec::with_capacity(SHORTLIST);
            for c in v {
                if spread.len() == SHORTLIST {
                    break;
                }
                let far_enough = spread.iter().all(|&(_, _, x, y)| {
                    let (dx, dy) = (c.2 - x, c.3 - y);
                    dx * dx + dy * dy >= SPREAD * SPREAD
                });
                if far_enough {
                    spread.push(c);
                }
            }
            spread
                .into_iter()
                .max_by_key(|&(s, doorstep_clear, x, y)| {
                    (water_in_reach(x, y), bloom_months(x, y), doorstep_clear, s)
                })
                .map(|(_, _, x, y)| (x, y))
        };
        let best = pick(best).or(fallback).unwrap_or((cx, cy));
        self.hive_pos = best;
        // Reveal a starting neighbourhood of hexes around the hive.
        for (x, y) in hex::disc(best.0, best.1, 5) {
            self.reveal(x, y);
        }
    }
}

/// Move `cur` toward `target` by at most `rate`, without overshooting. Used to
/// grow a patch's forage up to its current bloom cap, or decay it back down when
/// the species falls out of season.
/// Close `k` of the gap between `cur` and `target`. Unlike a flat step this
/// slows as it closes, so a patch drawn on at a steady rate `d` settles at
/// `target - d/k` instead of either sitting at the ceiling or collapsing to
/// bare: foraging pressure reads as a *level*, not a switch. Draw harder than
/// `k * target` and the patch is genuinely being over-worked, and does strip.
fn relax(cur: f32, target: f32, k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    let next = cur + (target - cur) * k;
    // Snap the last sliver so an out-of-season patch reaches a true zero rather
    // than trailing an asymptote forever.
    if (target - next).abs() < 1e-3 {
        target
    } else {
        next
    }
}

/// Positional (RNG-free) result of world-gen's parallel pass 1 for one tile:
/// its terrain, elevation, bloom-field strength and any named-landmark plot.
/// Pass 2 walks these in order to add forage, keeping RNG draws deterministic.
#[derive(Clone, Copy)]
struct TilePlan {
    terrain: Terrain,
    elevation: f32,
    bloom: f32,
    landmark: Option<Plot>,
}

/// A deterministic per-tile seed for the seasonal flora pass, mixing the world
/// seed with the tile index so each flowering tile draws its own stable plant
/// set (and the same one every year).
fn tile_flora_seed(seed: u32, i: u32) -> u64 {
    (seed as u64).wrapping_mul(0x9E3779B97F4A7C15) ^ (i as u64).wrapping_mul(0xD1B54A32D192ED03)
}

/// Re-dress an existing patch as a different species for the new season,
/// keeping its flower `density` (the tile's coverage) but recomputing its
/// capacities, colour and stores for the new plant. Capacities are drawn from a
/// per-(tile, species) seed so a given tile's leatherwood (say) is the same
/// size every summer.
fn reseat_patch(f: &mut FlowerPatch, seed: u32, i: u32, species: Species, t: f32) {
    let cap = 20.0 + f.density * 60.0;
    let (nectar_share, pollen_share) = species.yield_shares();
    let mut state = tile_flora_seed(seed, i) ^ (species as u64).wrapping_mul(0x85EBCA6B69B9773D);
    let n_jit = 0.85 + 0.30 * frac(&mut state);
    let p_jit = 0.85 + 0.30 * frac(&mut state);
    let max_nectar = cap * nectar_share * n_jit;
    let max_pollen = cap * pollen_share * p_jit * POLLEN_YIELD_SCALE;

    // How hard this tile was being worked, measured against the outgoing
    // plant's ceiling for the month we are moving into (the caller has already
    // reflowed levels onto it). The new plant inherits that draw-down rather
    // than an arbitrary fraction, so a tile nobody is foraging comes into
    // blossom at its full seasonal offering — the swap is a change of crop, not
    // an event a patch has to recover from — while one under pressure stays
    // under pressure. Keeping species swaps off the regrowth queue this way is
    // what stops a third of the year being spent re-settling the whole island.
    let was = f.species.bloom_at(t);
    let share = |level: f32, ceiling: f32| {
        if ceiling > 0.0 {
            (level / ceiling).clamp(0.0, 1.0)
        } else {
            1.0
        }
    };
    let n_share = share(f.nectar, f.max_nectar * was);
    let p_share = share(f.pollen, f.max_pollen * was);

    f.species = species;
    f.max_nectar = max_nectar;
    f.max_pollen = max_pollen;
    f.pollen_ratio = max_pollen / (max_nectar + max_pollen).max(1e-3);
    f.color = species.color();
    let bloom = species.bloom_at(t);
    f.nectar = max_nectar * bloom * n_share;
    f.pollen = max_pollen * bloom * p_share;
}

fn make_patch(rng: &mut impl Rng, species: Species, min_d: f32, max_d: f32) -> FlowerPatch {
    let density = rng.random_range(min_d..max_d);
    // Overall floral yield of the patch, before the nectar/pollen split.
    let cap = 20.0 + density * 60.0;
    // The species decides how the patch's yield splits between nectar and
    // pollen, so leatherwood is a nectar flow, wattle is a pollen source, and so
    // on. A little jitter keeps individual patches from being identical.
    let (nectar_share, pollen_share) = species.yield_shares();
    let n_jit = 0.85 + 0.30 * rng.random::<f32>();
    let p_jit = 0.85 + 0.30 * rng.random::<f32>();
    let max_nectar = cap * nectar_share * n_jit;
    let max_pollen = cap * pollen_share * p_jit * POLLEN_YIELD_SCALE;
    // Displayed "share of the blossom oriented to pollen", derived from the
    // actual capacities so the tile panel's N/P figures stay truthful.
    let pollen_ratio = max_pollen / (max_nectar + max_pollen).max(1e-3);
    let color = species.color();
    // Start partway to the species' full bloom; regenerate() then settles each
    // patch to wherever its bloom window currently sits.
    FlowerPatch {
        species,
        density,
        pollen_ratio,
        nectar: max_nectar * rng.random_range(0.3..0.8),
        max_nectar,
        pollen: max_pollen * rng.random_range(0.3..0.8),
        max_pollen,
        color,
        regrowing: true,
    }
}

/// Seasonal availability description for the UI.
pub fn season_flower_desc(season: Season) -> &'static str {
    match season {
        Season::Spring => "flowers abundant",
        Season::Summer => "flowers plentiful",
        Season::Autumn => "flowers fading",
        Season::Winter => "few flowers",
    }
}

#[cfg(test)]
mod tests {
    use super::super::tasmania::tile_of_lonlat;
    use super::*;
    use crate::sim::flora::month_day;
    use crate::sim::time::{Clock, DAYS_PER_MONTH, TICKS_PER_DAY};
    use rand::{SeedableRng, rngs::StdRng};

    #[test]
    fn spreyton_is_apple_country() {
        let mut rng = StdRng::seed_from_u64(3);
        let world = World::tasmania(3, &mut rng);
        let (sx, sy) = tile_of_lonlat(146.32, -41.25); // Spreyton
        // The landmark seeding should paint the locality with apple blossom.
        let mut apples = 0;
        for dy in -6..=6 {
            for dx in -6..=6 {
                let sp = world.flowers(sx + dx, sy + dy).map(|f| f.species);
                if sp == Some(Species::AppleBlossom) {
                    apples += 1;
                }
            }
        }
        assert!(
            apples > 10,
            "Spreyton should be dense apple blossom, got {apples}"
        );
    }

    #[test]
    fn huon_orchards_grow_cherries_beside_apples() {
        let mut rng = StdRng::seed_from_u64(3);
        let mut world = World::tasmania(3, &mut rng);
        let sites = landmark_sites();
        let huon = sites
            .iter()
            .find(|s| s.landmark.name == "Huon Valley")
            .unwrap();
        let ((cx, cy), r) = (huon.centre, huon.radius);
        let count = |world: &World| {
            let (mut apples, mut cherries) = (0, 0);
            for y in cy - r..=cy + r {
                for x in cx - r..=cx + r {
                    match world.flowers(x, y).map(|f| f.species) {
                        Some(Species::AppleBlossom) => apples += 1,
                        Some(Species::CherryBlossom) => cherries += 1,
                        _ => {}
                    }
                }
            }
            (apples, cherries)
        };
        // The cherries once lost every tile to the apples and never grew.
        let (apples, cherries) = count(&world);
        assert!(
            apples > 2000 && cherries > 1000,
            "the Huon grows {apples} apple and {cherries} cherry tiles"
        );
        // The seasonal reseat leaves the orchards where they are.
        world.settle_flora(month_day(Month::January));
        assert_eq!(count(&world), (apples, cherries));
    }

    #[test]
    fn bloom_windows_drive_seasonal_forage() {
        // A single apple-blossom patch offers forage in spring and none in the
        // depth of winter, because regeneration tracks the species' bloom curve.
        let make_world = || {
            let mut r = StdRng::seed_from_u64(1);
            let patch = make_patch(&mut r, Species::AppleBlossom, 0.85, 0.86);
            let mut w = World {
                w: 1,
                h: 1,
                tiles: vec![Tile {
                    terrain: Terrain::Meadow,
                    elevation: 0.5,
                    explored: true,
                }],
                hive_pos: (0, 0),
                seed: 1,
                on_tasmania: false,
                flora_sites: Vec::new(),
                flora: Vec::new(),
                flora_at: Default::default(),
                flora_day: None,
                flora_plan: Vec::new(),
                active: Vec::new(),
                rows: Default::default(),
            };
            w.set_flowers(0, 0, patch);
            w
        };
        let mut spring = make_world();
        let mut winter = make_world();

        // Midday in September (day 1) vs midday in deep winter/July (day 40).
        use super::super::time::{Month, TICKS_PER_DAY};
        let spring_clock = Clock {
            tick: TICKS_PER_DAY + 1000,
        };
        let winter_clock = Clock {
            tick: 40 * TICKS_PER_DAY + 1000,
        };
        assert_eq!(spring_clock.month(), Month::September);
        assert_eq!(winter_clock.month(), Month::July);
        for _ in 0..400 {
            spring.regenerate(&spring_clock);
            winter.regenerate(&winter_clock);
        }
        let s = spring.flowers_at(0).copied().unwrap();
        let w = winter.flowers_at(0).copied().unwrap();
        assert!(
            s.nectar > w.nectar + 1.0,
            "spring nectar {} should beat winter {}",
            s.nectar,
            w.nectar
        );
        assert!(
            w.nectar < 1.0,
            "apple blossom should be dormant in winter, got {}",
            w.nectar
        );
    }

    #[test]
    fn flowering_site_reads_bare_out_of_season() {
        use super::super::time::{Month, TICKS_PER_DAY};
        // A procedural meadow flowering site grows the island's ground flora
        // (wildflower/clover/blackberry — all warm-season plants), so it should
        // carry blossom in high summer and sit bare in the depth of winter, when
        // the seasonal pass has no in-season plant to present.
        let make = || {
            let mut r = StdRng::seed_from_u64(9);
            let patch = make_patch(&mut r, Species::WhiteClover, 0.6, 0.61);
            World {
                w: 1,
                h: 1,
                tiles: vec![Tile {
                    terrain: Terrain::Meadow,
                    elevation: 0.5,
                    explored: true,
                }],
                hive_pos: (0, 0),
                seed: 9,
                on_tasmania: false,
                flora_sites: vec![0],
                flora: vec![Some(patch)],
                flora_at: HashMap::from([(0, 0)]),
                flora_day: None,
                flora_plan: Vec::new(),
                active: Vec::new(),
                rows: Default::default(),
            }
        };
        // Day 16 ≈ January (midsummer), day 40 ≈ July (midwinter).
        let summer_clock = Clock {
            tick: 16 * TICKS_PER_DAY + 1000,
        };
        let winter_clock = Clock {
            tick: 40 * TICKS_PER_DAY + 1000,
        };
        assert_eq!(summer_clock.month(), Month::January);
        assert_eq!(winter_clock.month(), Month::July);

        let mut summer = make();
        let mut winter = make();
        for _ in 0..500 {
            summer.regenerate(&summer_clock);
            winter.regenerate(&winter_clock);
        }
        let s = summer.flowers_at(0).copied().unwrap();
        let w = winter.flowers_at(0).copied().unwrap();
        assert!(
            s.in_bloom(Month::January),
            "summer site should be in blossom"
        );
        assert!(
            !w.in_bloom(Month::July),
            "winter site should read bare (bloom {}, nectar {}, pollen {})",
            w.species.bloom(Month::July),
            w.nectar,
            w.pollen,
        );
    }

    #[test]
    fn seasonal_swap_preserves_flower_density() {
        use super::super::time::TICKS_PER_DAY;
        // Swapping which plant is on show for the season must keep the tile's
        // flower *coverage* (density) — only the species/capacities change.
        let mut r = StdRng::seed_from_u64(5);
        let patch = make_patch(&mut r, Species::WhiteClover, 0.7, 0.71);
        let density = patch.density;
        let mut world = World {
            w: 1,
            h: 1,
            tiles: vec![Tile {
                terrain: Terrain::Meadow,
                elevation: 0.5,
                explored: true,
            }],
            hive_pos: (0, 0),
            seed: 5,
            on_tasmania: false,
            flora_sites: vec![0],
            flora: vec![Some(patch)],
            flora_at: HashMap::from([(0, 0)]),
            flora_day: None,
            flora_plan: Vec::new(),
            active: Vec::new(),
            rows: Default::default(),
        };
        world.regenerate(&Clock {
            tick: 40 * TICKS_PER_DAY,
        });
        assert!((world.flowers_at(0).copied().unwrap().density - density).abs() < 1e-6);
    }

    /// A hand-built single-patch world, indexed so regeneration can find it.
    fn one_patch_world(species: Species) -> World {
        let mut r = StdRng::seed_from_u64(7);
        let patch = make_patch(&mut r, species, 0.85, 0.86);
        let mut w = World {
            w: 1,
            h: 1,
            tiles: vec![Tile {
                terrain: Terrain::Meadow,
                elevation: 0.5,
                explored: true,
            }],
            hive_pos: (0, 0),
            seed: 1,
            on_tasmania: false,
            flora_sites: Vec::new(),
            flora: Vec::new(),
            flora_at: Default::default(),
            flora_day: None,
            flora_plan: Vec::new(),
            active: Vec::new(),
            rows: Default::default(),
        };
        w.set_flowers(0, 0, patch);
        w
    }

    #[test]
    fn a_row_is_stamped_when_the_fog_lifts_on_it_and_not_otherwise() {
        let mut w = World::from_seed(12, MapKind::Procedural { w: 60, h: 40 });
        let before: Vec<u64> = (0..w.h).map(|y| w.row_epoch(y)).collect();
        // Revealing ground already seen is not a change.
        w.reveal(4, 9);
        let after_first = w.row_epoch(9);
        assert_ne!(after_first, before[9], "the fog lifting left no mark");
        w.reveal(4, 9);
        assert_eq!(w.row_epoch(9), after_first, "revealing twice counted twice");
        for y in 0..w.h {
            if y != 9 {
                assert_eq!(
                    w.row_epoch(y),
                    before[y as usize],
                    "row {y} was stamped too"
                );
            }
        }
    }

    #[test]
    fn forage_stamps_a_row_only_when_the_patch_changes_how_it_looks() {
        // The whole point of stamping rows rather than rebuilding on a timer:
        // nectar moves constantly and almost never changes what the map draws.
        // If every sip stamped a row the old whole-island rebuild would be
        // back, just spelled differently.
        let mut w = one_patch_world(Species::AppleBlossom);
        let settled = Clock {
            tick: 8 * TICKS_PER_DAY + 1000,
        };
        w.settle_flora(settled.total_days());
        {
            let mut f = w.forage_mut(0, 0).unwrap();
            f.nectar = 20.0;
            f.pollen = 20.0;
        }
        let quiet = w.row_epoch(0);
        {
            // A forager's load off a well-stocked patch: nothing to see.
            let mut f = w.forage_mut(0, 0).unwrap();
            f.nectar -= 1.0;
        }
        assert_eq!(w.row_epoch(0), quiet, "an ordinary sip stamped the row");
        {
            // Taking the last of the nectar changes what the tile offers.
            let mut f = w.forage_mut(0, 0).unwrap();
            f.nectar = 0.0;
        }
        assert_ne!(
            w.row_epoch(0),
            quiet,
            "a patch worked out left the map none the wiser"
        );
    }

    #[test]
    fn regrowth_back_over_the_threshold_stamps_the_row() {
        // The other direction: a stripped patch coming back into offer.
        let mut w = one_patch_world(Species::AppleBlossom);
        let noon = Clock {
            tick: 8 * TICKS_PER_DAY + 1000,
        };
        w.settle_flora(noon.total_days());
        {
            let mut f = w.forage_mut(0, 0).unwrap();
            f.nectar = 0.0;
            f.pollen = 0.0;
        }
        let stripped = w.row_epoch(0);
        let mut steps = 0;
        while w.flowers(0, 0).is_some_and(|f| !f.has_nectar()) && steps < 500 {
            w.regenerate(&Clock {
                tick: noon.tick + steps * 25,
            });
            steps += 1;
        }
        assert!(
            w.flowers(0, 0).unwrap().has_nectar(),
            "the patch never grew back"
        );
        assert_ne!(
            w.row_epoch(0),
            stripped,
            "the blossom came back without the map hearing of it"
        );
    }

    #[test]
    fn a_change_of_crop_stamps_the_row_it_happened_on() {
        // A seasonal reseat repaints the tile in a different species' colour,
        // which is as visible a change as any.
        let mut w = World::from_seed(12, MapKind::Procedural { w: 60, h: 40 });
        w.settle_flora(0);
        let mut swaps = 0;
        for day in 1..200 {
            let before: Vec<Species> = w
                .flora_slots()
                .iter()
                .map(|f| f.as_ref().unwrap().species)
                .collect();
            let stamps: Vec<u64> = (0..w.h).map(|y| w.row_epoch(y)).collect();
            w.settle_flora(day);
            for (n, &was) in before.iter().enumerate() {
                if w.flora_slots()[n].as_ref().unwrap().species == was {
                    continue;
                }
                swaps += 1;
                let y = w.flora_sites[n] as i32 / w.w;
                assert_ne!(
                    w.row_epoch(y),
                    stamps[y as usize],
                    "day {day}: site {n} changed crop with no mark on its row"
                );
            }
        }
        assert!(
            swaps > 0,
            "no site ever changed crop, so this proves nothing"
        );
    }

    #[test]
    fn regrowth_reaches_every_flowering_tile() {
        // Regeneration walks `flora_sites` rather than the grid, so this is the
        // guard on that index staying complete: strip a patch bare and it must
        // still climb back.
        let mut world = one_patch_world(Species::AppleBlossom);
        assert_eq!(world.flora_sites, vec![0], "the patch must be indexed");

        // Settle the species for the day first; reseating resets levels. The
        // ceiling below is read at the *day* the clock is on rather than the
        // middle of its month: the bloom calendar now moves every game-day, so
        // mid-September is no longer what a patch is climbing toward on the
        // second of the month. The test still says what it always said — a
        // stripped patch regrows to its bloom ceiling — against the ceiling
        // that actually applies.
        let noon = Clock {
            tick: TICKS_PER_DAY + 1000,
        };
        world.regenerate(&noon);
        let cap = {
            let mut f = world.forage_mut(0, 0).unwrap();
            f.nectar = 0.0;
            f.max_nectar * f.species.bloom_at(day_coord(noon.total_days()))
        };
        assert!(cap > 0.0, "apple blossom should be in bloom in September");

        for _ in 0..200 {
            world.regenerate(&noon);
        }
        let now = world.flowers_at(0).unwrap().nectar;
        assert!(
            now > cap * 0.9,
            "a stripped patch should regrow to its bloom ceiling ({now:.2} of {cap:.2})"
        );
    }

    #[test]
    fn foraging_pressure_reads_as_a_level_not_a_switch() {
        // The property the level-of-detail forager has to preserve, and the
        // reason regrowth relaxes toward its ceiling instead of stepping at a
        // flat rate. Heavier draw must settle a patch *proportionally* lower,
        // so that over-stocking a yard shows up as diminishing returns rather
        // than a cliff between "untouched" and "bare".
        let noon = Clock {
            tick: TICKS_PER_DAY + 1000,
        };
        let settle = |draw_frac: f32| -> f32 {
            let mut w = one_patch_world(Species::AppleBlossom);
            w.regenerate(&noon);
            let ceiling = {
                let f = w.flowers_at(0).unwrap();
                f.max_nectar * f.species.bloom_at(day_coord(noon.total_days()))
            };
            let draw = ceiling * draw_frac;
            for _ in 0..600 {
                w.regenerate(&noon);
                let mut f = w.forage_mut(0, 0).unwrap();
                f.nectar = (f.nectar - draw).max(0.0);
            }
            w.flowers_at(0).unwrap().nectar / ceiling
        };

        let idle = settle(0.0);
        let light = settle(0.005);
        let heavy = settle(0.015);

        assert!(idle > 0.95, "an unworked patch sits at its bloom ceiling");
        // The margin here used to be 0.95, which is *exactly* the equilibrium
        // this draw settles at: regrowth closes a tenth of the gap each step,
        // so a draw of 0.005 of the ceiling per step rests at 1 - 0.005/0.1 of
        // it. Asserting strictly below 0.95 of an idle patch therefore tested
        // which way the last float bit rounded, not the model, and the daily
        // calendar moving the ceiling was enough to tip it. The claim being
        // made — a worked patch sits measurably below an unworked one — is
        // unchanged; only the bar has been moved off the analytic answer.
        assert!(
            light < idle * 0.98,
            "a worked patch sits measurably below an unworked one ({light:.2} vs {idle:.2})"
        );
        assert!(
            heavy < light * 0.95,
            "working it harder must push it lower still ({heavy:.2} vs {light:.2})"
        );
        assert!(
            heavy > 0.0,
            "a sustainable draw leaves the patch alive, not stripped"
        );
    }

    #[test]
    fn a_worked_patch_joins_the_regrowth_queue_and_drops_out_when_full() {
        // The whole point of the queue: regeneration costs something only while
        // a patch is actually recovering. Taking from one puts it back on;
        // reaching its ceiling takes it off again.
        let noon = Clock {
            tick: TICKS_PER_DAY + 1000,
        };
        let mut w = one_patch_world(Species::AppleBlossom);

        // Run until the landscape has settled and the queue has drained.
        for _ in 0..400 {
            w.regenerate(&noon);
        }
        assert!(
            w.active.is_empty(),
            "a settled island should leave nothing to regenerate"
        );

        // A forager takes a load.
        {
            let mut f = w.forage_mut(0, 0).expect("the tile has flowers");
            f.nectar -= 5.0;
        }
        assert_eq!(w.active, vec![0], "taking forage should queue the patch");

        // It stays queued while it climbs back, then leaves of its own accord.
        let mut steps = 0;
        while !w.active.is_empty() && steps < 1000 {
            w.regenerate(&noon);
            steps += 1;
        }
        assert!(steps > 1, "regrowth should take more than a single step");
        assert!(
            w.active.is_empty(),
            "a patch back at its ceiling should leave the queue"
        );
    }

    #[test]
    fn a_patch_worked_every_step_is_queued_only_once() {
        // Membership is mirrored on the patch so a tile under constant
        // foraging can't be pushed onto the queue again and again.
        let noon = Clock {
            tick: TICKS_PER_DAY + 1000,
        };
        let mut w = one_patch_world(Species::AppleBlossom);
        for _ in 0..100 {
            w.regenerate(&noon);
            let mut f = w.forage_mut(0, 0).unwrap();
            f.nectar = (f.nectar - 0.1).max(0.0);
        }
        assert_eq!(w.active.len(), 1, "queued once, however often it is worked");
    }

    #[test]
    fn a_month_rollover_moves_the_ceiling_without_queueing_unworked_patches() {
        // A patch's level is its seasonal ceiling times however far bees have
        // drawn it down. Only the draw-down is a recovery process, so when the
        // calendar moves the ceiling an unworked patch should simply land on
        // the new one with nothing to regrow. Otherwise every patch on the
        // island would be off-target every game-day and the queue would be
        // full all year.
        //
        // The ceilings here are read at the clock's *day*, not the middle of
        // its month, because that is the scale the calendar now moves on.
        let mut w = one_patch_world(Species::AppleBlossom);
        let september = Clock {
            tick: TICKS_PER_DAY + 1000,
        };
        for _ in 0..600 {
            w.regenerate(&september);
        }
        assert!(w.active.is_empty(), "settled within the month");
        let before = w.flowers_at(0).unwrap();
        let (species, ceiling_ratio) = (
            before.species,
            before.nectar
                / (before.max_nectar * before.species.bloom_at(day_coord(september.total_days()))),
        );
        assert!(
            (ceiling_ratio - 1.0).abs() < 0.01,
            "an unworked patch sits at its ceiling"
        );

        // Four days per month, so this lands in the next one.
        let october = Clock {
            tick: september.tick + TICKS_PER_DAY * DAYS_PER_MONTH,
        };
        assert_ne!(october.month(), september.month(), "should be a new month");
        w.regenerate(&october);

        let after = w.flowers_at(0).unwrap();
        assert!(
            w.active.is_empty(),
            "an unworked patch has nothing to regrow when only the season moved"
        );
        if after.species == species {
            let want = after.max_nectar * after.species.bloom_at(day_coord(october.total_days()));
            assert!(
                (after.nectar - want).abs() < after.max_nectar * 0.01,
                "and should be sitting on the new month's ceiling"
            );
        }
    }

    #[test]
    fn a_month_rollover_carries_depletion_across() {
        // The other half of the same rule: what bees took stays taken. A patch
        // worked down to a fraction of its ceiling is still at that fraction
        // after the season moves, and is still queued to recover.
        let mut w = one_patch_world(Species::AppleBlossom);
        let september = Clock {
            tick: TICKS_PER_DAY + 1000,
        };
        for _ in 0..600 {
            w.regenerate(&september);
        }

        // Work it down to a quarter of what it was offering.
        let species = {
            let mut f = w.forage_mut(0, 0).unwrap();
            f.nectar *= 0.25;
            f.species
        };

        let october = Clock {
            tick: september.tick + TICKS_PER_DAY * DAYS_PER_MONTH,
        };
        w.regenerate(&october);

        let after = w.flowers_at(0).unwrap();
        if after.species == species {
            let ceiling =
                after.max_nectar * after.species.bloom_at(day_coord(october.total_days()));
            assert!(ceiling > 0.0, "apple blossom still in bloom in October");
            let share = after.nectar / ceiling;
            // At most the one regrowth step this call ran, not a reset.
            let one_step = 0.25 + 0.75 * REGEN_FRAC;
            assert!(
                (0.24..=one_step + 0.01).contains(&share),
                "the draw-down should survive the change of month (share {share:.2})"
            );
            assert!(
                !w.active.is_empty(),
                "and the patch should still be queued to recover"
            );
        }
    }

    // -----------------------------------------------------------------------
    // The flowering-site index is the save format's positional key: saves do
    // not store the map, they rebuild it from the seed and restore each
    // patch's forage level by its position in `flora_sites` (see
    // `app::pack_forage`). The tests below are the guard on that index — its
    // contents, its order and its length — surviving every change to how
    // flowers are stored.
    // -----------------------------------------------------------------------

    /// A fingerprint of the whole flora index: its length, every tile index in
    /// order, and each patch's species, density and capacities.
    fn flora_fingerprint(w: &World) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x1000_0000_01b3);
        };
        mix(w.flora_sites.len() as u64);
        for (n, &i) in w.flora_sites.iter().enumerate() {
            mix(i as u64);
            match w.flora_slots()[n].as_ref() {
                Some(f) => {
                    mix(f.species as u64);
                    mix(f.density.to_bits() as u64);
                    mix(f.max_nectar.to_bits() as u64);
                    mix(f.max_pollen.to_bits() as u64);
                }
                None => mix(0xdead_beef),
            }
        }
        h
    }

    #[test]
    fn the_same_seed_builds_the_same_landscape_twice() {
        let (a, b) = (
            World::from_seed(12, MapKind::Procedural { w: 240, h: 160 }),
            World::from_seed(12, MapKind::Procedural { w: 240, h: 160 }),
        );
        for (ta, tb) in a.tiles.iter().zip(b.tiles.iter()) {
            assert_eq!(ta.terrain, tb.terrain);
            assert_eq!(ta.elevation, tb.elevation);
        }
        assert_eq!(a.flora_sites, b.flora_sites);
        assert_eq!(a.hive_pos, b.hive_pos);
        assert_eq!(flora_fingerprint(&a), flora_fingerprint(&b));
    }

    #[test]
    fn the_flora_index_is_the_one_the_players_saves_were_written_against() {
        // The golden record. A save stores forage levels by position in
        // `flora_sites`, so if this test fails the player's saved landscape
        // will be restored onto the wrong patches — silently. Only change
        // these numbers alongside a save migration.
        let w = World::from_seed(12, MapKind::Procedural { w: 240, h: 160 });
        assert_eq!(w.flora_sites.len(), 12_619);
        assert_eq!(&w.flora_sites[..8], &[24, 25, 26, 27, 28, 29, 30, 31]);
        assert_eq!(
            &w.flora_sites[w.flora_sites.len() - 8..],
            &[
                38_265, 38_266, 38_267, 38_268, 38_269, 38_270, 38_271, 38_272
            ]
        );
        assert_eq!(flora_fingerprint(&w), 0xe531_f042_9d33_3c91);
    }

    /// A fingerprint of *which tiles carry a patch*, and in what order —
    /// nothing about what grows on them. This is precisely what a save's
    /// forage block is keyed on, so it is the thing that must not move.
    fn flora_site_fingerprint(w: &World) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x1000_0000_01b3);
        };
        mix(w.flora_sites.len() as u64);
        for &i in w.flora_sites.iter() {
            mix(i as u64);
        }
        h
    }

    #[test]
    fn the_first_yard_has_something_in_flower_nearly_all_year() {
        // The starter yard used to land in the middle of Spreyton's apples: a
        // monoculture that is spectacular for three weeks in September and a
        // dead zone for the other eleven months. A district is only worth
        // keeping bees in if it offers something most of the year.
        //
        // Two kilometres is about twelve hexes at this map scale (one hex is
        // ~0.17 km), and is roughly the radius a colony really works hard.
        //
        // Measured off each tile's *plants*, not off whatever happens to be
        // presented on the day the world was built. A tile with a second,
        // out-of-season plant really does feed bees in both seasons — it just
        // only ever shows one of them at a time — so reading `flowers().species`
        // here would undercount the hedgerows this package exists to add.
        for seed in [3u32, 42, 12] {
            let mut w = World::from_seed(seed, MapKind::Tasmania);
            w.plan_flora();
            let (hx, hy) = w.hive_pos;
            let mut per_month = [0.0f32; 12];
            for (x, y) in hex::disc(hx, hy, 12) {
                let Some(i) = w
                    .idx(x, y)
                    .and_then(|t| w.flora_at.get(&(t as u32)).copied())
                else {
                    continue;
                };
                let i = i as usize;
                let (Some(f), plants) = (w.flora[i].as_ref(), w.flora_plan[i]) else {
                    continue;
                };
                for (m, slot) in per_month.iter_mut().enumerate() {
                    let month = Month::from_index(m as u64);
                    let open = plants
                        .primary
                        .bloom(month)
                        .max(plants.secondary.map_or(0.0, |s| s.bloom(month)));
                    *slot += open * f.density;
                }
            }
            let peak = per_month.iter().copied().fold(0.0f32, f32::max);
            assert!(
                peak > 0.0,
                "seed {seed}: the first yard has no forage at all"
            );
            let worthwhile = per_month.iter().filter(|&&v| v >= peak * 0.15).count();
            assert!(
                worthwhile >= 9,
                "seed {seed}: the first yard is worth working in only {worthwhile} \
                 months of the year ({:?})",
                per_month.map(|v| (v / peak * 100.0) as i32)
            );
        }
    }

    #[test]
    fn the_real_islands_flowering_sites_are_where_they_have_always_been() {
        // The companion to the golden procedural record above, for the map
        // people actually play. These numbers were read off the parent commit
        // (58bac8d) *before* this work package touched anything, and they are
        // what a save written against that build will hand its forage block
        // back to.
        //
        // Deliberately keyed on the site list alone and not on what is growing
        // there: this package rewrote Tasmania's region menus, so the species
        // on a given tile have changed on purpose. What may never change is
        // which tiles are flowering tiles, and in what order. World-gen's
        // second pass walks every tile and makes the same draws whatever
        // species the menu hands back, which is why the one is free and the
        // other is not.
        let a = World::from_seed(3, MapKind::Tasmania);
        assert_eq!(a.flora_sites.len(), 721_542);
        assert_eq!(&a.flora_sites[..4], &[2012, 2013, 2014, 2015]);
        assert_eq!(
            &a.flora_sites[a.flora_sites.len() - 4..],
            &[7_071_914, 7_074_582, 7_074_583, 7_074_584]
        );
        assert_eq!(flora_site_fingerprint(&a), 0x44fc_5c51_281b_f34f);

        let b = World::from_seed(42, MapKind::Tasmania);
        assert_eq!(b.flora_sites.len(), 729_990);
        assert_eq!(&b.flora_sites[..4], &[130_994, 133_637, 133_638, 133_639]);
        assert_eq!(flora_site_fingerprint(&b), 0x9499_7549_af81_66f6);

        // The site list is what a save is keyed on, but the RNG stream that
        // fills it is what decides every patch's size, and a change there would
        // be just as silent. These cover both: species, density and both
        // capacities for all 1.45M patches across the two seeds, in order.
        // Recorded on `e2d78fb`, before the open sea stopped being stored.
        assert_eq!(flora_fingerprint(&a), 0x0b1f_6d82_d707_d34c);
        assert_eq!(flora_fingerprint(&b), 0x6ace_f5e6_0719_5821);
    }

    #[test]
    fn different_seeds_still_grow_different_islands() {
        // Seed variation is a feature: a new game has to be a new landscape.
        let a = World::from_seed(12, MapKind::Procedural { w: 240, h: 160 });
        let b = World::from_seed(13, MapKind::Procedural { w: 240, h: 160 });
        assert_ne!(a.flora_sites, b.flora_sites);
        assert!(
            a.tiles
                .iter()
                .zip(b.tiles.iter())
                .filter(|(x, y)| x.terrain != y.terrain)
                .count()
                > a.tiles.len() / 20,
            "two seeds should disagree about the terrain over much of the map"
        );
    }

    #[test]
    fn the_flora_index_stays_sorted_and_in_step_with_its_patches() {
        let mut w = World::from_seed(12, MapKind::Procedural { w: 240, h: 160 });
        let check = |w: &World, when: &str| {
            assert_eq!(w.flora_sites.len(), w.flora_slots().len(), "{when}");
            assert!(
                w.flora_sites.windows(2).all(|p| p[0] < p[1]),
                "{when}: sites must stay sorted and unique"
            );
            for (n, &i) in w.flora_sites.iter().enumerate() {
                let (x, y) = (i as i32 % w.w, i as i32 / w.w);
                assert_eq!(
                    w.flowers(x, y).map(|f| f.species),
                    w.flora_slots()[n].as_ref().map(|f| f.species),
                    "{when}: tile ({x}, {y}) disagrees with site {n}"
                );
            }
        };
        check(&w, "as generated");
        w.settle_flora(month_day(Month::January));
        check(&w, "after settling");
        w.reindex_flora();
        check(&w, "after reindexing");
        let clock = Clock {
            tick: 16 * TICKS_PER_DAY + 1000,
        };
        w.forage_mut(w.flora_sites[0] as i32 % w.w, w.flora_sites[0] as i32 / w.w)
            .unwrap()
            .nectar = 0.0;
        w.regenerate(&clock);
        check(&w, "after a regrowth pass");
    }

    #[test]
    fn a_change_of_season_never_changes_how_many_sites_there_are() {
        // A save holds two bytes per site, and demands exactly that many on
        // load. If a seasonal reseat could add or drop a site, a game saved in
        // one month would refuse its own forage in another.
        let mut w = World::from_seed(12, MapKind::Procedural { w: 240, h: 160 });
        let sites = w.flora_sites.clone();
        for m in 0..12 {
            w.settle_flora(month_day(Month::from_index(m)));
            assert_eq!(w.flora_sites, sites, "month {m} moved the index");
            assert_eq!(w.flora_slots().len(), sites.len(), "month {m}");
        }
    }

    #[test]
    fn flowers_can_be_put_on_a_tile_and_taken_off_again() {
        // The hand-built-world path: adding a patch keeps the index sorted, so
        // a fixture world indexes exactly as world-gen would have left it.
        let mut w = World::from_seed(12, MapKind::Procedural { w: 60, h: 40 });
        w.clear_all_flowers();
        assert!(w.flora_sites.is_empty());
        let mut r = StdRng::seed_from_u64(3);
        for &(x, y) in &[(20, 10), (5, 2), (31, 7)] {
            w.set_flowers(x, y, make_patch(&mut r, Species::WhiteClover, 0.5, 0.51));
        }
        assert_eq!(w.flora_sites, {
            let mut v: Vec<u32> = [(20, 10), (5, 2), (31, 7)]
                .iter()
                .map(|&(x, y)| (y * w.w + x) as u32)
                .collect();
            v.sort_unstable();
            v
        });
        assert!(w.flowers(5, 2).is_some());
        w.clear_flowers(5, 2);
        assert!(w.flowers(5, 2).is_none());
        assert_eq!(w.flora_sites.len(), 2);
        assert!(w.flowers(20, 10).is_some() && w.flowers(31, 7).is_some());
    }

    /// The old whole-grid scan `nearest_water` replaced: row-major over every
    /// tile, first tile winning an exact tie. The fast ring search must agree
    /// with this everywhere, so it is kept here as the reference.
    fn nearest_water_by_scan(world: &World, from: (i32, i32)) -> Option<(i32, i32)> {
        let origin = hex::center(from.0, from.1);
        let mut best: Option<((i32, i32), f32)> = None;
        for y in 0..world.h {
            for x in 0..world.w {
                if world
                    .get(x, y)
                    .map(|t| t.terrain == Terrain::Water)
                    .unwrap_or(false)
                {
                    let d = origin.dist(hex::center(x, y));
                    if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                        best = Some(((x, y), d));
                    }
                }
            }
        }
        best.map(|(p, _)| p)
    }

    #[test]
    fn the_nearest_water_search_answers_exactly_as_a_whole_map_scan_does() {
        // Hive placement and relocation both site the water crew off this, so
        // the ring search has to pick the same tile as the scan it replaced —
        // not merely one the same distance away.
        let world = World::from_seed(12, MapKind::Procedural { w: 60, h: 40 });
        for y in -2..world.h + 2 {
            for x in -2..world.w + 2 {
                assert_eq!(
                    world.nearest_water((x, y)),
                    nearest_water_by_scan(&world, (x, y)),
                    "from ({x},{y})"
                );
            }
        }
    }

    #[test]
    fn a_tie_for_nearest_water_goes_to_the_tile_the_old_scan_met_first() {
        // Two water tiles exactly as far from the hive: the whole-map scan took
        // whichever came first in row-major order, and so must the rings, which
        // reach both on the same step.
        let mut world = World::from_seed(12, MapKind::Procedural { w: 21, h: 21 });
        for t in world.tiles.iter_mut() {
            t.terrain = Terrain::Grass;
        }
        // Same column, one row above and one below: the stagger is identical in
        // both, so the two distances are bit-for-bit equal.
        world.get_mut(10, 8).unwrap().terrain = Terrain::Water;
        world.get_mut(10, 12).unwrap().terrain = Terrain::Water;
        assert_eq!(
            hex::center(10, 10).dist(hex::center(10, 8)),
            hex::center(10, 10).dist(hex::center(10, 12)),
        );
        assert_eq!(world.nearest_water((10, 10)), Some((10, 8)));
        assert_eq!(
            world.nearest_water((10, 10)),
            nearest_water_by_scan(&world, (10, 10))
        );
    }

    #[test]
    fn a_map_without_water_has_no_nearest_water() {
        // The rings grow to cover the whole grid rather than running forever.
        let mut world = World::from_seed(12, MapKind::Procedural { w: 30, h: 20 });
        for t in world.tiles.iter_mut() {
            t.terrain = Terrain::Grass;
        }
        assert_eq!(world.nearest_water((5, 5)), None);
    }

    #[test]
    #[ignore = "builds the whole island and scans it per sample; run with --release --ignored"]
    fn the_nearest_water_search_agrees_with_a_whole_map_scan_on_tasmania() {
        // The real map is where the shortcut matters and where it could go
        // wrong: 7.26M tiles, an open sea all round and inland lakes. One whole
        // scan per sample is ~10 ms, so this is sampled and kept out of the
        // default run.
        let mut rng = StdRng::seed_from_u64(42);
        let world = World::tasmania(42, &mut rng);
        for n in 0..120u32 {
            let from = (
                (n.wrapping_mul(2_654_435_761) % world.w as u32) as i32,
                (n.wrapping_mul(40_503).wrapping_add(7) % world.h as u32) as i32,
            );
            assert_eq!(
                world.nearest_water(from),
                nearest_water_by_scan(&world, from),
                "from {from:?}"
            );
        }
    }
}
