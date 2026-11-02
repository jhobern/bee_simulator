use noise::{Fbm, NoiseFn, Perlin};
use rand::{Rng, RngExt, SeedableRng, rngs::StdRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::flora::{
    LandmarkSite, Plot, Species, TilePlants, day_coord, flora_menu, frac, landmark_plot,
    landmark_sites, pick_species_form, procedural_flora, tile_plants, town_menu,
};
use super::hex;
use super::hive::GATHER_BITE;
use super::scale::store_units;
use super::tasmania::{self, TAS_SCALE, UrbanClass, VegClass, region_of, urban_at};
use super::time::{Clock, Month, Season};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Terrain {
    Grass,
    Meadow,
    Forest,
    Water,
    Hill,
    /// Built-up ground: roofs, roads and the gardens between them (see
    /// [`super::tasmania::urban_at`]). Derived at world-gen from the tile's
    /// urban class, never saved, and never laid over forest or water — see
    /// [`TilePlan::urban`] for why that restriction is load-bearing.
    Town,
    /// Buttongrass moorland: the waterlogged, treeless sedgeland that covers
    /// 8.66% of Tasmania and nearly a quarter of the West Coast.
    ///
    /// It is here, and no other vegetation class is, because it is the island's
    /// one great *forage desert* — buttongrass and the sedges with it are
    /// wind-pollinated and offer a colony nothing at all. A player whose
    /// flight radius is half moorland has to be able to see that at a glance,
    /// which no amount of reading the tile under the cursor would give them.
    Moor,
}

impl Terrain {
    /// Every terrain, so a sweep over the map's kinds cannot quietly miss one
    /// when a variant is added. Order is the enum's own and carries no meaning.
    pub const ALL: [Terrain; 7] = [
        Terrain::Grass,
        Terrain::Meadow,
        Terrain::Forest,
        Terrain::Water,
        Terrain::Hill,
        Terrain::Town,
        Terrain::Moor,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Terrain::Grass => "Grassland",
            Terrain::Meadow => "Meadow",
            Terrain::Forest => "Forest",
            Terrain::Water => "Water",
            Terrain::Hill => "Hill",
            Terrain::Town => "Town",
            Terrain::Moor => "Moorland",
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
    /// Hold this patch in blossom whatever the month, ignoring its species'
    /// bloom window.
    ///
    /// **This is a property of the fixture, not of the plant.** Nothing on a
    /// real map ever sets it, and it makes no claim that (say) clover flowers
    /// in July. It exists so [`World::test_map`] can be a viewer: a map whose
    /// whole purpose is to show how each species is drawn is useless if two
    /// thirds of it is standing bare because of the date. A colony living on
    /// such a map is in endless summer, so its population and stores mean
    /// nothing — which is fine, because nobody is measuring a colony there.
    ///
    /// Defaulted rather than saved: a world is rebuilt from its seed and map
    /// kind on load, so the test map's patches come back with this set the
    /// same way they were built.
    #[serde(default)]
    pub forced_bloom: bool,
}

impl FlowerPatch {
    /// Whether there is a forager's mouthful standing on this patch — see
    /// [`crate::sim::hive::GATHER_BITE`]. The floor is a bee's bite rather
    /// than a bare unit so that it goes on meaning the same quantity of nectar
    /// when the comb scale changes what a unit is worth.
    pub fn has_nectar(&self) -> bool {
        self.nectar >= GATHER_BITE
    }
    pub fn has_pollen(&self) -> bool {
        self.pollen >= GATHER_BITE
    }
    /// Whether the patch should read as *in blossom* right now: either its
    /// species is in its bloom window this month, or it still has forage on
    /// offer. Off-season and depleted patches return `false`, so the map and
    /// forage view can draw the tile bare (bare trees, no blossom, no bees).
    pub fn in_bloom(&self, month: Month) -> bool {
        self.forced_bloom
            || self.species.bloom(month) > 0.0
            || self.has_nectar()
            || self.has_pollen()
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
        // A forced patch sits at its full ceiling all year, so regrowth has
        // somewhere to climb to in every month and the blossom never fades.
        if self.forced_bloom {
            return (self.max_nectar, self.max_pollen);
        }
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
///
/// Fog-of-war lives outside the tile too, in [`World::fog`], for the same kind
/// of reason: once the open sea stopped being stored there was no tile to hang
/// a per-coordinate flag on (see [`TileGrid`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tile {
    pub terrain: Terrain,
    /// What grows here, as TASVEG groups it. Terrain says what the tile looks
    /// like and whether a bee can land on it; this says what it is worth to
    /// her, and four of the eleven classes draw as one `Forest`.
    pub veg: VegClass,
    /// Whether a bee can drink here without the tile being open water: a creek
    /// or a drain runs through it. A creek is metres across and a hex is 170,
    /// so it can never sensibly *be* water, but the water crew does not care
    /// about that distinction and neither does the bee.
    pub drinkable: bool,
    /// Height above sea level, in **metres**. See [`ELEV_FULL_SCALE_M`].
    pub elevation: f32,
}

/// Edge of a storage chunk, in tiles.
///
/// Chunks trade two things off. Small chunks follow the coastline closely and
/// waste less sea inside the land chunks, but there are more of them and each
/// carries an `Option<Box<…>>` in a table covering the whole rectangle. Large
/// chunks have a cheap table and swallow whole bays of sea.
///
/// Measured on the real island (2670×2720, 64% ocean) with the
/// `worldgen_timing` diagnostic, the share of the rectangle actually stored is
/// 16 → 38.7% (10989 of 28390 chunks), 32 → 41.0% (2909 of 7140), 64 → 44.9%
/// (796 of 1806), 128 → 51.9% (230 of 462). 32 keeps nearly all of the saving
/// 16 gets for a quarter of the chunk table, and gives the generator a band of
/// 32 rows to work in, which is what keeps pass 1's scratch buffer small (see
/// [`World::build`]).
const CHUNK: i32 = 32;

/// How many rows world-gen plans at once, a whole number of chunk rows.
///
/// One chunk row (32 rows) keeps the scratch buffer smallest but hands rayon
/// only 85k tiles per dispatch, which on the small procedural maps is not
/// enough work to cover the fan-out: generation there measured ~20% slower
/// than the old whole-grid pass. Eight chunk rows is 683k tiles of plans on
/// Tasmania — a tenth of the whole-grid buffer this replaces — and measured
/// peak RSS is within 1 MiB of what one chunk row gives (107.7 MiB against
/// 106.8 MiB), while world-gen comes back under its old time everywhere:
/// Tasmania 295 ms against 326 ms, the procedural maps 14.3 ms and 37.0 ms
/// against 13.4 ms and 36.2 ms.
const BAND: i32 = CHUNK * 8;

/// The tile every un-stored coordinate reads as: open ocean at sea level.
///
/// This is exactly what world-gen writes for a tile off the land mask — pass 1
/// short-circuits an off-mask tile to `Terrain::Water` at elevation `0.0` with
/// no noise lookups at all — so synthesising it costs nothing in fidelity.
static SEA: Tile = Tile {
    terrain: Terrain::Water,
    veg: VegClass::Unmapped,
    drinkable: false,
    elevation: 0.0,
};

/// The tile grid, held in square chunks so the open sea costs nothing.
///
/// The Tasmania map is the whole 2670×2720 rectangle around the island, and
/// about 64% of its 7.26M tiles are open ocean carrying no information: pass 1
/// already gives them a fast path with no noise lookups and pass 2 gives them
/// no RNG draws and no flora. Storing them was ~37 MB of identical structs and,
/// worse, 4.6M tiles on every full-grid walk.
///
/// A chunk is allocated only when world-gen finds a tile in it that is on the
/// land mask; everywhere else [`TileGrid::get`] hands back [`SEA`]. Inland
/// water — the Tamar, the Derwent, the highland lakes — is *on* the land mask
/// and so is stored like any other tile; only the ocean outside the coastline
/// is synthesised.
///
/// [`World::idx`] is deliberately untouched by any of this. It is still
/// `y * w + x` over the full rectangle, because that numbering is what
/// `flora_sites` holds and what a save's forage block is keyed on.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TileGrid {
    w: i32,
    h: i32,
    /// Chunk columns; `chunks.len()` is this times the number of chunk rows.
    cw: i32,
    chunks: Vec<Option<Box<[Tile]>>>,
}

impl TileGrid {
    fn new(w: i32, h: i32) -> Self {
        let (w, h) = (w.max(0), h.max(0));
        let cw = (w as u32).div_ceil(CHUNK as u32) as i32;
        let ch = (h as u32).div_ceil(CHUNK as u32) as i32;
        Self {
            w,
            h,
            cw,
            chunks: vec![None; (cw * ch) as usize],
        }
    }

    /// Which chunk a coordinate lives in and where inside it, or `None` off the
    /// map.
    #[inline]
    fn slot(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        let c = (y / CHUNK) * self.cw + x / CHUNK;
        let o = (y % CHUNK) * CHUNK + x % CHUNK;
        Some((c as usize, o as usize))
    }

    /// The tile at `(x, y)`, synthesising open sea where no chunk is stored.
    /// `None` only off the edge of the map.
    #[inline]
    fn get(&self, x: i32, y: i32) -> Option<&Tile> {
        let (c, o) = self.slot(x, y)?;
        Some(match &self.chunks[c] {
            Some(tiles) => &tiles[o],
            None => &SEA,
        })
    }

    /// The tile at `(x, y)` to write to, or `None` if it is off the map **or
    /// open sea**. See [`World::get_mut`] for why the sea is not allocated.
    #[inline]
    fn get_mut(&mut self, x: i32, y: i32) -> Option<&mut Tile> {
        let (c, o) = self.slot(x, y)?;
        self.chunks[c].as_mut().map(|tiles| &mut tiles[o])
    }

    /// Make chunk `c` real, filled with open sea, and hand it over to be
    /// written. World-gen is the only caller: it allocates a chunk the first
    /// time the land mask says the chunk holds any land at all.
    fn chunk_mut(&mut self, c: usize) -> &mut [Tile] {
        self.chunks[c].get_or_insert_with(|| vec![SEA; (CHUNK * CHUNK) as usize].into_boxed_slice())
    }

    fn allocated(&self) -> usize {
        self.chunks.iter().flatten().count()
    }

    fn total(&self) -> usize {
        self.chunks.len()
    }
}

/// Fog-of-war, one bit per tile index, least-significant bit first within each
/// byte — exactly the packing a save stores, so the block goes straight across
/// in both directions without a per-tile loop.
///
/// Exploration moved off the tile when the open sea stopped being stored. A sea
/// coordinate has no tile to carry a flag, and allocating a 4096-tile chunk the
/// first time a scout flew out over the water would have put back a slab of the
/// very storage [`TileGrid`] exists to remove — the coast is where the player
/// spends the whole game. As a bitset the fog is 886 KiB for the whole island
/// whether none of it or all of it has been seen.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Fog {
    bits: Vec<u8>,
    /// Bumped whenever a seen tile is fogged over again, which play never
    /// does but tests and a restored overlay can. Lets a cache of "all of
    /// this is already seen" (see [`World::refogged`]) know to start again.
    #[serde(skip)]
    refogged: u64,
}

impl Fog {
    fn new(tiles: usize) -> Self {
        Self {
            bits: vec![0u8; tiles.div_ceil(8)],
            refogged: 0,
        }
    }

    #[inline]
    fn seen(&self, i: usize) -> bool {
        self.bits
            .get(i >> 3)
            .is_some_and(|b| (b >> (i & 7)) & 1 == 1)
    }

    #[inline]
    fn set(&mut self, i: usize, seen: bool) {
        if let Some(b) = self.bits.get_mut(i >> 3) {
            if seen {
                *b |= 1 << (i & 7);
            } else {
                self.refogged += (*b >> (i & 7)) as u64 & 1;
                *b &= !(1 << (i & 7));
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct World {
    pub w: i32,
    pub h: i32,
    pub(crate) tiles: TileGrid,
    /// Which tiles the player has seen. See [`Fog`].
    #[serde(default)]
    pub(crate) fog: Fog,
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
    pub(crate) flora_at: HashMap<u32, u32, ahash::RandomState>,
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
    /// A drone congregation area that holds its drones whatever the season,
    /// though like any other it only flies in the afternoon.
    /// Set only by [`World::test_map`], for the same reason as
    /// [`FlowerPatch::forced_bloom`]: a viewer should not make you wait for a
    /// spring afternoon. Rebuilt with the world from its seed, never saved.
    #[serde(skip)]
    pub pinned_dca: Option<(i32, i32)>,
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum MapKind {
    /// The baked real map of Tasmania (the default).
    #[default]
    Tasmania,
    /// The old procedural noise island, at the given grid size.
    Procedural { w: i32, h: i32 },
    /// A tiny hand-laid sampler holding one tile of every kind, for checking
    /// every scene quickly without hunting across Tasmania. See
    /// [`World::test_map`].
    TestMap,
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
        self.tiles.get(x, y)
    }

    /// The tile at `(x, y)` to write to — `None` off the map, and also `None`
    /// on open sea, which is not stored (see [`TileGrid`]).
    ///
    /// Refusing to allocate is a deliberate policy, not an oversight. The
    /// alternative was to materialise a chunk on demand so every coordinate
    /// could be written; the only thing in the game that ever wrote to a sea
    /// tile was the fog-of-war flag, and that has moved into [`Fog`], where it
    /// costs a bit rather than a 4096-tile chunk. Nothing else mutates terrain
    /// after world-gen, so there is no caller left that needs the sea to be
    /// real — and giving one away quietly would let the island grow back a
    /// chunk at a time exactly along the coast the player works.
    ///
    /// World-gen does not go through here: it writes whole chunks it has
    /// already decided to allocate.
    pub fn get_mut(&mut self, x: i32, y: i32) -> Option<&mut Tile> {
        self.tiles.get_mut(x, y)
    }

    /// Every tile of the rectangle `[x0, x1) × [y0, y1)` clipped to the map, as
    /// `(x, y, &Tile)` in row-major order, synthesising open sea where no chunk
    /// is stored.
    ///
    /// This is how view code walks the map without learning about chunks, and
    /// it yields rows in order so a caller that stamps or caches per row still
    /// sees each row's tiles together.
    pub fn tiles_in(
        &self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
    ) -> impl Iterator<Item = (i32, i32, &Tile)> {
        let (x0, y0) = (x0.max(0), y0.max(0));
        let (x1, y1) = (x1.min(self.w), y1.min(self.h));
        (y0..y1).flat_map(move |y| {
            (x0..x1).filter_map(move |x| self.tiles.get(x, y).map(|t| (x, y, t)))
        })
    }

    /// Every tile of the map, as `(x, y, &Tile)` in row-major order — the
    /// sparse-storage replacement for walking a flat `Vec<Tile>`.
    pub fn tiles(&self) -> impl Iterator<Item = (i32, i32, &Tile)> {
        self.tiles_in(0, 0, self.w, self.h)
    }

    /// How many tiles the map covers, stored or not.
    pub fn tile_count(&self) -> usize {
        (self.w.max(0) as usize) * (self.h.max(0) as usize)
    }

    /// Chunks actually allocated, and chunks the rectangle would need if every
    /// tile were stored. The gap is the open sea this storage does not pay for;
    /// reported by the `worldgen_timing` diagnostic.
    pub fn chunk_use(&self) -> (usize, usize) {
        (self.tiles.allocated(), self.tiles.total())
    }

    /// Tiles one allocated chunk holds, so a diagnostic can turn a chunk count
    /// into a stored-tile count without knowing the chunk size.
    pub fn tiles_per_chunk(&self) -> usize {
        (CHUNK * CHUNK) as usize
    }

    /// Change every *stored* tile. Open sea is not stored and is left as it is;
    /// on the procedural maps the tests use, every tile is stored, so this
    /// reaches all of them. For tests and tools — the whole map is assumed to
    /// have changed, so every row is stamped.
    pub fn repaint_tiles(&mut self, mut f: impl FnMut(&mut Tile)) {
        for chunk in self.tiles.chunks.iter_mut().flatten() {
            for t in chunk.iter_mut() {
                f(t);
            }
        }
        self.touch_all_rows();
    }

    /// Whether the player has seen `(x, y)`. Off-map coordinates read as
    /// unexplored.
    #[inline]
    pub fn explored(&self, x: i32, y: i32) -> bool {
        self.idx(x, y).is_some_and(|i| self.fog.seen(i))
    }

    /// Whether revealing `(x, y)` would change nothing: it is seen already, or
    /// off the map where there is nothing to see.
    pub fn nothing_to_reveal(&self, x: i32, y: i32) -> bool {
        self.idx(x, y).is_none_or(|i| self.fog.seen(i))
    }

    /// How many times seen ground has been fogged over again. Unchanged means
    /// everything seen at the last reading is still seen.
    pub fn refogged(&self) -> u64 {
        self.fog.refogged
    }

    /// Set (or clear) the fog on one tile, stamping the row if it moved. Use
    /// [`World::reveal`] for the game's own scouting, which also reports a
    /// newly-found forage site.
    pub fn set_explored(&mut self, x: i32, y: i32, seen: bool) {
        let Some(i) = self.idx(x, y) else { return };
        if self.fog.seen(i) != seen {
            self.fog.set(i, seen);
            self.touch_row(y);
        }
    }

    /// How many tiles the player has seen.
    pub fn explored_count(&self) -> usize {
        self.fog.bits.iter().map(|b| b.count_ones() as usize).sum()
    }

    /// Lift (or lay) the fog over the whole map at once. For tests and tools
    /// that want a known landscape the player can already see all of, or none
    /// of.
    pub fn set_all_explored(&mut self, seen: bool) {
        self.fog.refogged += !seen as u64;
        self.fog.bits.fill(if seen { 0xff } else { 0 });
        let spare = self.tile_count() % 8;
        // Leave the padding bits of the last byte clear, so the fog block a
        // save carries is still exactly one bit per real tile.
        if seen
            && spare != 0
            && let Some(last) = self.fog.bits.last_mut()
        {
            *last = (1u8 << spare) - 1;
        }
        self.touch_all_rows();
    }

    /// The fog overlay exactly as a save stores it: one bit per tile index,
    /// row-major, least-significant bit first within each byte.
    pub fn fog_bits(&self) -> &[u8] {
        &self.fog.bits
    }

    /// Put a saved fog overlay back. Tiles beyond the overlay (e.g. a grid that
    /// somehow grew) are left unexplored.
    pub fn set_fog_bits(&mut self, bits: &[u8]) {
        let want = self.tile_count().div_ceil(8);
        self.fog.refogged += 1;
        self.fog.bits.clear();
        self.fog.bits.extend(bits.iter().take(want).copied());
        self.fog.bits.resize(want, 0);
        self.touch_all_rows();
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
    /// this island (99.9% of Tasmanian land is within 50 tiles of it, the worst
    /// tile 77), so that reads a few thousand tiles instead of all 7.26M. With
    /// no water on the map at all the rings grow to cover it and the cost falls
    /// back to the old full scan, which is the only case that needs one.
    ///
    /// What counts as water here is `Terrain::Water` **or** a `drinkable` tile.
    /// S12 split the one baked water grid into open water, which is areal, and
    /// the creek network, which is lines; a bee drinks from a creek without the
    /// creek being a lake, and the hive's water crew has always been willing to
    /// fly to one. Testing only `Terrain::Water` after that split would have
    /// put just 96.8% of land within 50 hexes of water against the 99.9% the
    /// map had before, and taken the worst tile from 77 hexes to 320 — a bee's
    /// whole foraging range, four times over, for a drink. With creeks counted
    /// it measures 99.83% within 50 hexes and a worst of 61, over a 7,235-hex
    /// sample of the island.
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
                .map(|t| t.terrain == Terrain::Water || t.drinkable)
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

    /// The flowering sites within `radius` hexes of `pos`, as `(x, y)`, in
    /// tile-index order. Binary-searches each row's slice of the sorted
    /// [`World::flora_sites`], so it costs a search per row plus the sites
    /// found rather than a lookup per tile of the disc.
    pub fn flora_near(&self, pos: (i32, i32), radius: i32) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        let (x0, x1) = ((pos.0 - radius).max(0), (pos.0 + radius).min(self.w - 1));
        if x0 > x1 {
            return out;
        }
        // The disc's furthest rows are straight up and down its own column.
        let (y0, y1) = ((pos.1 - radius).max(0), (pos.1 + radius).min(self.h - 1));
        for y in y0..=y1 {
            let lo = (y * self.w + x0) as u32;
            let hi = (y * self.w + x1) as u32;
            let from = self.flora_sites.partition_point(|&i| i < lo);
            for &i in self.flora_sites[from..].iter().take_while(|&&i| i <= hi) {
                let at = ((i as i32) % self.w, y);
                if crate::sim::hex::distance(at, pos) <= radius {
                    out.push(at);
                }
            }
        }
        out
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
            && !self.fog.seen(i)
        {
            self.fog.set(i, true);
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
    /// hand — world-gen, and rebuilding the flora index. Until the calendar is
    /// first set nobody knows which patches are off their ceiling; the first
    /// [`World::settle_flora`] rebuilds the queue with only the ones that are.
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
        // Through `targets`, not `bloom_at`, so there is exactly one
        // definition of what a patch's ceiling is. Reading the bloom window
        // directly here would quietly ignore anything that overrides the
        // ceiling -- as `FlowerPatch::forced_bloom` does, which would see the
        // test map's blossom wound to nothing on the first day of a month its
        // plant does not flower in.
        let was = f.targets(from);
        Self::rescale_patch(f, was, to);
    }

    /// Lay a patch nobody has foraged onto its ceiling at `to`, the first time
    /// the calendar is set. A patch is built standing at its full capacity, so
    /// this is a reflow from "everything in flower": whatever share of
    /// capacity it holds carries onto the day's ceiling. A fresh patch lands
    /// exactly at rest; one somebody emptied by hand stays empty.
    fn lay_patch(f: &mut FlowerPatch, to: f32) {
        Self::rescale_patch(f, (f.max_nectar, f.max_pollen), to);
    }

    fn rescale_patch(f: &mut FlowerPatch, (was_n, was_p): (f32, f32), to: f32) {
        let (now_n, now_p) = f.targets(to);
        // A patch that wasn't blooming has no draw-down to carry, so it
        // simply takes up its new ceiling.
        let share = |level: f32, was: f32| {
            if was > 0.0 {
                (level / was).clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        f.nectar = now_n * share(f.nectar, was_n);
        f.pollen = now_p * share(f.pollen, was_p);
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
        let want_tree = self
            .get(x, y)
            .is_some_and(|t| matches!(t.terrain, Terrain::Forest));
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
        // Vegetation first, region second: what grows here is decided by the
        // TASVEG class under the tile, with the region only tilting the mix
        // (see `flora_menu`). On the procedural map there is no vegetation
        // layer at all, so it keeps its own flat menu.
        // A town hex is gardens, whatever the vegetation layer beneath it
        // says, so it takes the town menu. Read off the *stored* terrain, the
        // same place `want_tree` above is read from, which is what keeps this
        // in step with the `built_up` test world-gen's second pass makes.
        let menu = if !self.on_tasmania {
            procedural_flora()
        } else if self.get(x, y).is_some_and(|t| t.terrain == Terrain::Town) {
            town_menu(region_of(x, y))
        } else {
            flora_menu(
                self.get(x, y).map_or(VegClass::Unmapped, |t| t.veg),
                region_of(x, y),
            )
        };
        tile_plants(menu, tile_seed, want_tree).unwrap_or(TilePlants {
            primary: Species::Wildflower,
            secondary: None,
        })
    }

    /// What each flowering site has growing on it, parallel to
    /// [`World::flora_sites`]: the cached plan when it is in step, otherwise
    /// worked out afresh (a world straight from [`World::from_seed`] has not
    /// planned yet).
    pub(crate) fn site_plans(&self) -> std::borrow::Cow<'_, [TilePlants]> {
        if self.flora_plan.len() == self.flora_sites.len() {
            return std::borrow::Cow::Borrowed(&self.flora_plan);
        }
        let landmarks = if self.on_tasmania {
            landmark_sites()
        } else {
            Vec::new()
        };
        std::borrow::Cow::Owned(
            self.flora_sites
                .par_iter()
                .map(|&i| self.site_plants(&landmarks, i))
                .collect(),
        )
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
            match from {
                Some(from) => Self::reflow_patch(f, from, to),
                None => Self::lay_patch(f, to),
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

    /// A hand-built world of uniform ground, with no flowers and nothing
    /// explored. `elevation` is in metres, like every other tile height. For
    /// tests and tools that want a known landscape to put their own fixtures
    /// on; world-gen uses [`World::build`].
    pub fn flat(w: i32, h: i32, terrain: Terrain, elevation: f32) -> World {
        let mut tiles = TileGrid::new(w, h);
        for c in 0..tiles.chunks.len() {
            tiles.chunk_mut(c).fill(Tile {
                terrain,
                veg: VegClass::Unmapped,
                drinkable: false,
                elevation,
            });
        }
        World {
            w,
            h,
            tiles,
            fog: Fog::new((w.max(0) as usize) * (h.max(0) as usize)),
            hive_pos: (0, 0),
            seed: 1,
            on_tasmania: false,
            flora_sites: Vec::new(),
            flora: Vec::new(),
            flora_at: HashMap::default(),
            flora_day: None,
            flora_plan: Vec::new(),
            active: Vec::new(),
            rows: Default::default(),
            pinned_dca: None,
        }
    }

    pub fn generate(w: i32, h: i32, seed: u32, rng: &mut impl Rng) -> World {
        Self::build(w, h, seed, rng, Layers::default(), (w / 2, h / 2))
    }

    /// A tiny hand-laid sampler map: one tile of every kind, laid out in a
    /// grid, as a fast alternative to hunting across Tasmania when checking
    /// how things are drawn.
    ///
    /// It holds one patch of **every** [`Species`] — so every forage scene and
    /// every blossom is one click away — plus one bare tile of every
    /// [`Terrain`], which is what reaches the scenes that have no flowers in
    /// them at all (open water, and the empty-ground fallbacks). Each species
    /// sits on the terrain that suits its growth form, so the map view is
    /// readable and `gui::forage::draw_scene` is driven through all of its
    /// branches.
    ///
    /// Two things make it a *fixture* rather than a small world:
    ///
    /// * [`World::flora_plan`] is filled in here rather than left for
    ///   [`World::plan_flora`] to derive. The monthly reseat re-picks each
    ///   tile's plants from its region menu, which would scramble a hand-laid
    ///   layout within a game-month; a pre-filled plan is already in step with
    ///   the flowering index, so the derivation is skipped and every tile keeps
    ///   the species it was given. Each plan entry has no secondary, so
    ///   [`TilePlants::presented`] can only ever return the one species.
    /// * The whole map starts explored. There is no fog to walk off, because
    ///   the point is to reach a scene in one click.
    ///
    /// Every patch is also held in blossom all year
    /// ([`FlowerPatch::forced_bloom`]), because a viewer that hides two thirds
    /// of its subject behind the date is not a viewer. The cost is that a
    /// colony here lives in endless summer, so nothing about its population or
    /// its stores means anything — measure colonies on Tasmania.
    ///
    /// Around the showcase, small enough to sit on one screen
    /// ([`World::TEST_SIZE`]):
    ///
    /// * **Mountains** east of the showcase: a steep cone and a sheer
    ///   escarpment, for the relief shading.
    /// * **A sea** down the east edge, wide enough that its middle
    ///   ([`World::TEST_OPEN_WATER`]) is open water with a coast in sight. Open
    ///   sea *out* of sight of land needs ~40 km of water, which no one-screen
    ///   map holds; check that one in mid Bass Strait.
    /// * **Wild country** to the south: forest for a second yard
    ///   ([`World::TEST_YARD2`]), its pond, and the wild colonies, swarm and
    ///   bait hives `Wild::test_fixture` puts there, and a drone congregation
    ///   ([`World::pinned_dca`]) that
    ///   flies every afternoon, all year.
    pub fn test_map(seed: u32, rng: &mut impl Rng) -> World {
        use super::flora::GrowthForm;

        // Four rows of seven hold the species -- 22 of them, so the fourth
        // row is part empty; then a row of bare ground, one tile per terrain;
        // then the row the hive sits on.
        const W: i32 = 7;
        const H: i32 = 6;
        let bare_row = H - 2;
        let hive_row = H - 1;

        let (mw, mh) = Self::TEST_SIZE;
        let mut world = World::flat(mw, mh, Terrain::Grass, Self::TEST_ELEVATION[0]);
        world.seed = seed;
        world.lay_test_country();

        // Every species, on the terrain its growth form belongs to, so the
        // overworld reads sensibly and each scene is entered the way the game
        // would enter it.
        let mut planted: Vec<(u32, Species)> = Vec::with_capacity(Species::ALL.len());
        for (n, &species) in Species::ALL.iter().enumerate() {
            let (x, y) = (n as i32 % W, n as i32 / W);
            debug_assert!(y < bare_row, "the species rows must not reach the bare row");
            let terrain = match species.form() {
                GrowthForm::Tree => Terrain::Forest,
                GrowthForm::Bush => Terrain::Hill,
                GrowthForm::Rows => Terrain::Grass,
                GrowthForm::Meadow => Terrain::Meadow,
                // The garden scene is entered on the terrain rather than on
                // the plant (see `gui::forage::draw_scene`), so the showcase
                // has to put a cottage garden on a town tile for the showcase
                // to show what the game would.
                GrowthForm::Garden => Terrain::Town,
            };
            world.set_terrain(x, y, terrain);
            // A generous, near-uniform density: the tiles are here to be
            // looked at, and a sparse draw would hide the very differences
            // between species this map exists to show. Held in blossom all
            // year for the same reason -- see `FlowerPatch::forced_bloom`.
            let mut patch = make_patch(rng, species, 0.75, 0.85);
            patch.forced_bloom = true;
            patch.nectar = patch.max_nectar;
            patch.pollen = patch.max_pollen;
            world.set_flowers(x, y, patch);
            if let Some(i) = world.idx(x, y) {
                planted.push((i as u32, species));
            }
        }

        // One bare tile of each terrain. These are the only way to reach the
        // scenes that are drawn from terrain alone -- open water above all,
        // which short-circuits ahead of any flowers.
        for (x, terrain) in Self::TEST_TERRAINS.iter().enumerate() {
            world.set_terrain(x as i32, bare_row, *terrain);
        }

        // The hive goes on plain ground with the bare water tile directly
        // above it, so the foragers have somewhere to drink.
        let hive = (W / 2, hive_row);
        debug_assert_eq!(
            Self::TEST_TERRAINS[(W / 2) as usize],
            Terrain::Water,
            "the hive must sit under the bare water tile"
        );
        world.hive_pos = hive;

        // Pin the layout against the monthly reseat. `flora_sites` is sorted
        // by tile index and `flora_plan` is parallel to it, so the plan is
        // built by looking each site's species back up rather than by assuming
        // the planting order survived.
        let species_at: HashMap<u32, Species> = planted.into_iter().collect();
        world.flora_plan = world
            .flora_sites
            .iter()
            .map(|i| TilePlants {
                primary: species_at.get(i).copied().unwrap_or(Species::Wildflower),
                secondary: None,
            })
            .collect();

        world.pinned_dca = Some(Self::TEST_DCA);
        world.set_all_explored(true);
        world
    }

    /// The test map's size: one screen of hexes at a zoom that still shows the
    /// map markers' labels.
    pub const TEST_SIZE: (i32, i32) = (56, 36);
    /// The test map's second yard, in the wild country.
    pub const TEST_YARD2: (i32, i32) = (14, 28);
    /// The second yard's pond.
    const TEST_POND: (i32, i32) = (16, 26);
    /// The test map's always-on drone congregation.
    pub const TEST_DCA: (i32, i32) = (24, 30);
    /// Open water on the test map, out of the shallows with a coast in sight.
    pub const TEST_OPEN_WATER: (i32, i32) = (48, 18);
    /// Where the test map's sea begins.
    const TEST_SEA_X: i32 = 40;
    /// Where the test map's wild country begins.
    const TEST_WILD_Y: i32 = 18;

    /// Everything on the test map outside the showcase: the mountains, the
    /// sea and the wild country. See [`World::test_map`].
    fn lay_test_country(&mut self) {
        let (mw, mh) = Self::TEST_SIZE;
        for y in 0..mh {
            for x in 0..mw {
                let (terrain, elevation) = if x >= Self::TEST_SEA_X {
                    (Terrain::Water, 0.0)
                } else if y >= Self::TEST_WILD_Y {
                    (Terrain::Forest, 420.0)
                } else if x >= 9 {
                    Self::test_mountain(x, y)
                } else {
                    continue;
                };
                if let Some(t) = self.get_mut(x, y) {
                    t.terrain = terrain;
                    t.elevation = elevation;
                }
            }
            self.touch_row(y);
        }
        let pond = Self::TEST_POND;
        if let Some(t) = self.get_mut(pond.0, pond.1) {
            t.terrain = Terrain::Water;
            t.elevation = 380.0;
        }
        self.touch_row(pond.1);
    }

    /// The test map's mountains at `(x, y)`: a 1.7 km cone that rises from
    /// the valley in eight hexes, and east of it a plateau that ends in a
    /// kilometre-high cliff one row deep.
    fn test_mountain(x: i32, y: i32) -> (Terrain, f32) {
        let d = super::hex::distance((x, y), (20, 8)) as f32;
        let cone = 150.0 + 1550.0 * (1.0 - d / 8.0).max(0.0);
        let plateau = if (29..=37).contains(&x) {
            if y < 9 { 1250.0 } else { 120.0 }
        } else {
            150.0
        };
        let e = cone.max(plateau);
        let terrain = match e {
            e if e >= 1100.0 => Terrain::Moor,
            e if e >= 600.0 => Terrain::Hill,
            e if e >= 300.0 => Terrain::Forest,
            _ => Terrain::Grass,
        };
        (terrain, e)
    }

    /// Elevation per [`Terrain`] on the test map, in metres and in the same
    /// order as [`World::TEST_TERRAINS`]. Hills stand up and water lies low so
    /// the overworld's relief shading has something true to draw.
    ///
    /// The town sits low, as Tasmania's do — every one of them is on a river
    /// mouth or an estuary — and the moor sits high, because buttongrass is
    /// plateau and valley-floor country and the plateau is where a player
    /// meets most of it.
    const TEST_ELEVATION: [f32; 7] = [576.0, 640.0, 832.0, 192.0, 1344.0, 96.0, 960.0];
    /// The bare terrains the test map lays out, one per tile, in grid order.
    ///
    /// **Water must stay at index 3**: the hive is placed at column `W / 2`
    /// with the bare water tile directly above it, so the water crew has
    /// somewhere to drink, and [`World::test_map`] asserts it. The town and
    /// the moor went on the end, at the two free columns of the seven.
    const TEST_TERRAINS: [Terrain; 7] = [
        Terrain::Grass,
        Terrain::Meadow,
        Terrain::Forest,
        Terrain::Water,
        Terrain::Hill,
        Terrain::Town,
        Terrain::Moor,
    ];

    /// Paint one test-map tile, giving it the elevation that goes with its
    /// terrain so the overworld's relief is not flat where a hill is drawn.
    fn set_terrain(&mut self, x: i32, y: i32, terrain: Terrain) {
        let n = Self::TEST_TERRAINS
            .iter()
            .position(|t| *t == terrain)
            .unwrap_or(0);
        if let Some(tile) = self.get_mut(x, y) {
            tile.terrain = terrain;
            tile.elevation = Self::TEST_ELEVATION[n];
        }
        self.touch_row(y);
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
            MapKind::TestMap => World::test_map(seed, &mut rng),
        }
    }

    /// Build the real map of Tasmania: the baked land mask decides sea vs land,
    /// and the usual elevation/moisture/bloom noise dresses the land tiles with
    /// terrain and blossom. Ocean tiles are always [`Terrain::Water`], so the
    /// island sits in a real sea the coastal foragers can draw water from. The
    /// starter colony is seeded in the apple country around Spreyton on the
    /// north coast (design §11.3).
    pub fn tasmania(seed: u32, rng: &mut impl Rng) -> World {
        use super::tasmania::{
            ElevPlane, TAS_COLS, TAS_ROWS, creek_mask, land_mask, tile_of_lonlat, veg_layer,
            water_mask,
        };
        let land = land_mask();
        let water = water_mask();
        let creek = creek_mask();
        let veg = veg_layer();
        let start = tile_of_lonlat(146.32, -41.25); // Spreyton
        Self::build(
            TAS_COLS,
            TAS_ROWS,
            seed,
            rng,
            Layers {
                land: Some(&land),
                water: Some(&water),
                creek: Some(&creek),
                veg: Some(&veg),
                elev: Some(ElevPlane::open()),
            },
            start,
        )
    }

    /// Shared world builder. With no land mask the whole grid is terrain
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
        mut maps: Layers,
        start: (i32, i32),
    ) -> World {
        let (land, water, creek) = (maps.land, maps.water, maps.creek);
        let elev_fbm = elevation_fbm(seed);
        let mut moist_fbm = Fbm::<Perlin>::new(seed.wrapping_add(1000));
        moist_fbm.octaves = 3;
        // Low-frequency "bloom" field: flowers only grow where this rises above
        // a threshold, so blossoms cluster into meadow fields separated by
        // barren stretches. Foragers must fly out to reach a flowering field
        // rather than finding nectar right on the hive's doorstep.
        let mut bloom_fbm = Fbm::<Perlin>::new(seed.wrapping_add(2000));
        bloom_fbm.octaves = 2;

        let escale = ELEV_SCALE;
        let mscale = 0.06_f64;
        let bscale = 0.018_f64;
        let mut tiles = TileGrid::new(w, h);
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

        // Does this chunk hold any land at all? Off-mask tiles are open sea and
        // are not stored, so a chunk the mask says is all sea is never
        // allocated — which on the real island is most of the rectangle. With
        // no mask (the procedural map) nothing is open sea and every chunk is
        // real; inland water is *on* the mask and is stored like any other
        // tile.
        let chunk_has_land = |cx: i32, cy: i32| -> bool {
            let Some(mask) = land else { return true };
            let (x1, y1) = (((cx + 1) * CHUNK).min(w), ((cy + 1) * CHUNK).min(h));
            (cy * CHUNK..y1).any(|y| {
                let row = y as usize * w as usize;
                mask[row + (cx * CHUNK) as usize..row + x1 as usize]
                    .iter()
                    .any(|&l| l)
            })
        };

        // The grid is generated a chunk-row at a time rather than all at once.
        // Pass 1's scratch buffer is one `TilePlan` per tile, and on Tasmania
        // holding all 7.26M of them at once cost more than the finished map
        // does — the peak this work package is here to bring down. A band is
        // 32 rows, 85 KiB of plans, and because the bands are walked in
        // ascending order and pass 2 still visits every tile of a band in
        // row-major order, the RNG draw sequence is exactly what the single
        // whole-grid loop made. That is load-bearing: `flora_sites` is the key
        // a save's forage block is written against.
        let (elev, moist, bloomf, lms) = (&elev_fbm, &moist_fbm, &bloom_fbm, &landmarks);
        let mut plans: Vec<TilePlan> = Vec::new();
        let mut heights: Vec<f32> = Vec::new();
        let veg_layer = maps.veg;
        let mut band = 0;
        while band < h {
            let band_end = (band + BAND).min(h);

            // The real island's heights come out of a zlib stream in step with
            // the bands, never all at once: the whole plane is 7.26 MB raw, an
            // eighth of the finished world, and nothing keeps it afterwards.
            // The predictor it is coded against only reaches to the row above,
            // so decoding in row order is what it wants anyway.
            if let Some(plane) = maps.elev.as_mut() {
                plane.band(band_end - band, &mut heights);
            }
            let heights = &heights[..];

            // Pass 1 (parallel, positional): everything that is a pure function
            // of a tile's coordinates — the three FBM noise fields, terrain,
            // and what (if anything) a named landmark plants on the tile. This
            // is the bulk of world-gen (≈9 Perlin evals per land tile) and it
            // holds no RNG state, so rayon fans it across cores. Ocean tiles off
            // the land mask keep the fast path (no noise lookups at all). The
            // collected order is preserved.
            (band * w..band_end * w)
                .into_par_iter()
                .map(|i| {
                    let (x, y) = (i % w, i / w);
                    let idx = i as usize;
                    let is_land = land.map(|m| m[idx]);
                    if is_land == Some(false) {
                        return TilePlan {
                            terrain: Terrain::Water,
                            veg: VegClass::Unmapped,
                            drinkable: false,
                            elevation: 0.0,
                            bloom: 0.0,
                            moist: 0.0,
                            landmark: None,
                            urban: None,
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
                    // The vegetation layer is sampled where pass 1 already
                    // stands rather than resampled onto the hex grid first:
                    // this walk is parallel and per-tile anyway, so a gather
                    // here is free, where a separate full-grid pass cost 17 ms
                    // and a 7.26 MB buffer to put the answer in.
                    let veg = veg_layer
                        .map(|l| l.veg_at(x, y))
                        .unwrap_or(VegClass::Unmapped);
                    let terrain = if veg_layer.is_some() {
                        // The real island: what grows here decides what this
                        // is. See `terrain_of_veg` — above all for why
                        // elevation is not allowed a say.
                        terrain_of_veg(veg)
                    } else if is_land.is_none() && e < 0.30 {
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
                    let landmark =
                        landmark_plot(lms, seed, (x, y), tile_flora_seed(seed, i as u32));
                    let elevation = if heights.is_empty() {
                        e * ELEV_FULL_SCALE_M
                    } else {
                        heights[idx - (band * w) as usize]
                    };
                    TilePlan {
                        terrain,
                        veg,
                        drinkable: creek.map(|m| m[idx]).unwrap_or(false),
                        elevation,
                        bloom,
                        moist: m,
                        landmark,
                        urban: urban_at(seed, x, y),
                    }
                })
                .collect_into_vec(&mut plans);

            // Give the band's chunks their storage before anything is written
            // into them, so the write below is a plain index.
            for cy in band / CHUNK..=(band_end - 1) / CHUNK {
                for cx in 0..tiles.cw {
                    if chunk_has_land(cx, cy) {
                        tiles.chunk_mut((cy * tiles.cw + cx) as usize);
                    }
                }
            }

            // Pass 2 (sequential): dress each tile with forage, drawing from
            // `rng`. Water tiles never bloom and draw nothing.
            for (n, plan) in plans.iter().enumerate() {
                let i = band * w + n as i32;
                let terrain = plan.terrain;
                let (x, y) = (i % w, i / w);
                // Whether this tile is going to be written out as a town, and
                // so draws its plants from the town menu rather than from the
                // vegetation under it. Worked out here rather than at the
                // bottom, where it used only to decide the terrain, because
                // the menu now needs it too; the condition is unchanged.
                let built_up = plan.urban.is_some()
                    && matches!(terrain, Terrain::Grass | Terrain::Meadow | Terrain::Hill);
                let menu = || {
                    if !on_tasmania {
                        procedural_flora()
                    } else if built_up {
                        town_menu(region_of(x, y))
                    } else {
                        flora_menu(plan.veg, region_of(x, y))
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
                } else if !on_tasmania {
                    // The procedural island has no vegetation layer, so it
                    // keeps the two terrain-keyed rules it was always built
                    // from: meadow flowers above a 0.50 bloom, forest above
                    // 0.58 on a 0.6 roll, and nothing else flowers at all.
                    // Routing it through `forage_rule` instead was tried and
                    // measured: it takes that map from 12,619 flowering sites
                    // to 11,843, which would break the one golden index the
                    // player's procedural saves are keyed on for no gain —
                    // the vegetation rules describe Tasmania, and there is no
                    // Tasmania here to describe.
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
                } else {
                    // What flowers, how often and how thickly comes from the
                    // tile's *vegetation*, not its terrain: four classes draw
                    // as one `Forest` and are worth quite different things to
                    // a colony (see `forage_rule`).
                    let (threshold, chance, lo, hi) = forage_rule(plan.veg);
                    if plan.bloom > threshold && rng.random::<f32>() < chance {
                        let roll = rng.random::<f32>();
                        let want_tree = matches!(terrain, Terrain::Forest);
                        let sp = crop.unwrap_or_else(|| pick_species_form(menu(), roll, want_tree));
                        // Strength runs on the bloom field above the class's
                        // own threshold, so a class that flowers readily still
                        // has thin edges and thick middles; moisture tilts it
                        // either side, which is the seed's own variation
                        // inside a class the data fixed.
                        let strength = ((plan.bloom - threshold) / (1.0 - threshold)
                            * (0.70 + 0.60 * plan.moist))
                            .clamp(0.0, 1.0);
                        let density = lo + (hi - lo) * strength;
                        Some(make_patch(rng, sp, density, 0.4 + 0.5 * strength))
                    } else {
                        None
                    }
                };
                if let Some(f) = flowers {
                    flora_sites.push(i as u32);
                    flora.push(Some(f));
                }
                // An unallocated chunk is open sea, and open sea is exactly
                // what `TileGrid::get` synthesises there, so there is nothing
                // to write.
                if let Some(t) = tiles.get_mut(x, y) {
                    // The town is written out only here, after every RNG draw
                    // has been taken against the base terrain, and only over
                    // the open ground a town is actually built on. Forest and
                    // water inside a footprint keep their terrain, which is
                    // also true to life: the Queens Domain and the Derwent are
                    // inside Hobart and are not gardens.
                    *t = Tile {
                        terrain: if built_up { Terrain::Town } else { terrain },
                        veg: plan.veg,
                        drinkable: plan.drinkable,
                        elevation: plan.elevation,
                    };
                }
            }
            band = band_end;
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
            fog: Fog::new((w.max(0) as usize) * (h.max(0) as usize)),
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
            pinned_dca: None,
        };
        world.place_hive(start);
        // No date yet, so no ceilings to compare against: queue everything and
        // let the first settle lay each patch on its ceiling and drop it.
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
        // `u16` rather than `i32`: these are per-row running counts, so the
        // largest value one can hold is the map's width (2670 on Tasmania),
        // and the table covers the whole rectangle -- 14 MiB instead of 29 MiB
        // of transient world-gen peak, which matters on a map whose stored
        // tiles now come to only 24 MiB.
        let mut psum = vec![0u16; stride * h as usize];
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
                n += i32::from(psum[base + xb as usize + 1] - psum[base + xa as usize]);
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
                    // Town counts as open ground here because the tiles it is
                    // laid over are the ones that already did: taking it out
                    // would move the starter yard off any locality that happens
                    // to have a village in it.
                    if !matches!(t.terrain, Terrain::Grass | Terrain::Meadow | Terrain::Town) {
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

/// How far apart the elevation noise's features are, in tiles per noise unit.
const ELEV_SCALE: f64 = 0.045;

/// Height the elevation noise's full 0..1 swing stands for, in metres — and
/// the ceiling a real elevation is held under.
///
/// [`Tile::elevation`] is in **metres above sea level**, not a 0..1 noise
/// value. Metres is what everything downstream of it actually wants: a lapse
/// rate is °C per kilometre, a snow line is a height, and a shaded-relief
/// slope is a rise over a run. The procedural island has no real heights of
/// its own, so its noise is stretched over this scale to give it some; 1,600 m
/// is Tasmania's own full scale, the GLO-90 mosaic topping out at 1,599 m over
/// Mount Ossa (surveyed at 1,617 m — 90 m postings round a sharp summit off).
pub const ELEV_FULL_SCALE_M: f32 = 1600.0;

/// What a vegetation class looks like on the map.
///
/// This replaced three noise thresholds (`e > 0.80 => Hill`, `m > 0.62 =>
/// Forest`, `m > 0.42 => Meadow`) that gave every region of the island the
/// same 14–16% forest and 45–52% meadow. Real Tasmania is **53.2% forest**,
/// and where that forest is — rainforest on the West Coast, dry eucalypt down
/// the east — is most of what a Tasmanian beekeeper knows about the island.
///
/// **Elevation is deliberately not consulted.** Measured over the baked
/// layers, 65.7% of Tasmanian land above 600 m is forest and 46.4% of land
/// above 1,000 m still is: the Central Plateau is wooded, not alpine, so an
/// elevation threshold for `Hill` would mislabel some 363,000 forested hexes.
/// The converse holds too — 99.9% of Highland treeless vegetation is already
/// above 600 m — so vegetation encodes "alpine" and elevation does not encode
/// "treeless". Height drives temperature (see [`super::time::Climate`]) and
/// the map's shading, and nothing else.
///
/// Two simplifications are worth naming, because they are visible on the map:
///
/// * **Plantations draw as pasture.** TASVEG puts hardwood and softwood
///   plantation (`FPH`, `FPS`, …, 2.75% of the state between them) inside
///   *Modified land*, and the baked layer carries only `VEG_GRP_CODE`, so a
///   plantation reads as `Grass` here. Separating it would mean re-baking
///   against `VEGCODE`, which is the same change that would be needed to split
///   weed infestation and recreational grassland out of the same group.
/// * **Lakes come from the water mask, not from here.** TASVEG's `OAQ`
///   ("water, sea") sits inside *Other natural environments* and covers the
///   ocean and the highland lakes alike, so this maps the whole group to
///   `Hill` — rock, scree and sand — and lets the separate OpenStreetMap water
///   mask paint the water, which it does at twice this layer's resolution.
fn terrain_of_veg(veg: VegClass) -> Terrain {
    match veg {
        // The four forest groups. They mean quite different things to a colony
        // — leatherwood grows in one of them and nowhere else — but they all
        // draw as woodland, which is why `Tile::veg` is kept beside the
        // terrain rather than folded into it.
        VegClass::DryEucalypt
        | VegClass::WetEucalypt
        | VegClass::Rainforest
        | VegClass::NonEucalypt => Terrain::Forest,
        // Tea-tree heath and coastal scrub: open, flowery ground, and the
        // saltmarshes read the same way at 170 m to a tile.
        VegClass::Scrub | VegClass::Wetland => Terrain::Meadow,
        // Buttongrass, and the one class that earned a new colour.
        VegClass::Moorland => Terrain::Moor,
        // Alpine ground above the treeline, and the rock, scree and sand of
        // the "other natural" group with it. Hill was 0.5% of the island under
        // the old noise threshold; this makes it 4.8%, in the right places.
        VegClass::HighlandTreeless | VegClass::OtherNatural => Terrain::Hill,
        // Pasture, cropland and native grassland: open worked ground, and in
        // truth the best forage in Tasmania.
        VegClass::NativeGrassland | VegClass::Modified => Terrain::Grass,
        // The bake fills every land cell by nearest-neighbour, so this is the
        // open sea — which pass 1 has already short-circuited to water — plus
        // the handful of hexes whose centre falls outside the baked land at
        // the vegetation layer's coarser grid. Pasture is the safe reading:
        // they are coastal slivers and small islands, and Bass Strait, where
        // most of them are, is 42.7% modified land.
        VegClass::Unmapped => Terrain::Grass,
    }
}

/// How readily a vegetation class flowers, and how thickly: the bloom-field
/// threshold a tile must clear, the chance it then takes, and the density
/// range a patch is laid down at.
///
/// These replaced two rules keyed on terrain — meadow flowered above a 0.50
/// bloom threshold, forest above 0.58 on a 0.6 roll, and grass never flowered
/// at all. Carrying those across unchanged would have been a disaster: meadow
/// falls from 48.7% of the island to 6.5% while grass rises to 25.5%, so the
/// island would have lost most of its forage to a rule that was written when
/// terrain was noise and "meadow" meant "wet-ish".
///
/// The ordering is the one a Tasmanian beekeeper would give, and it is the
/// *shape* that is being claimed here rather than any particular number:
/// modified land (clover pasture, canola, poppies, orchards, and blackberry
/// and gorse in every hedgerow) is the best ground on the island; tea-tree
/// scrub is the best of the native country per hectare; dry eucalypt is the
/// workhorse; wet eucalypt flowers irregularly fifty metres up and gives a
/// colony less; moorland and the alpine tops give almost nothing.
///
/// **Balance is explicitly deferred** (S12 owner ruling, 19 Oct 2026). What is
/// asserted is that the island's total flowering-tile count stays in a stated
/// band — see `the_island_still_flowers_about_as_much_as_it_did` — not that
/// any class is tuned.
///
/// The one number here that *was* fitted rather than judged is the overall
/// level. The chances were first set by eye at the shape above and measured at
/// 1,015,187 flowering tiles, 26.7% over the 801,327 the island carried before
/// S12 — too much new forage to hand the player as a side effect of a map
/// change. Every chance was then multiplied by 0.79 and rounded, which leaves
/// the ordering and the ratios between classes exactly as judged and moves
/// only the level; that measures 817,026, or 1.96% over the old figure. The
/// thresholds and densities were not touched, so the fit cost the shape
/// nothing.
fn forage_rule(veg: VegClass) -> (f32, f32, f32, f32) {
    match veg {
        // (bloom threshold, chance once over it, min density, max density)
        VegClass::Modified => (0.38, 0.68, 0.30, 0.62),
        VegClass::Scrub => (0.42, 0.62, 0.26, 0.54),
        VegClass::NativeGrassland => (0.46, 0.49, 0.22, 0.44),
        VegClass::DryEucalypt => (0.46, 0.49, 0.16, 0.34),
        VegClass::Rainforest => (0.48, 0.46, 0.14, 0.32),
        VegClass::NonEucalypt => (0.48, 0.46, 0.14, 0.30),
        VegClass::WetEucalypt => (0.54, 0.35, 0.10, 0.24),
        VegClass::Wetland => (0.56, 0.32, 0.10, 0.22),
        VegClass::OtherNatural => (0.66, 0.21, 0.08, 0.18),
        VegClass::HighlandTreeless => (0.72, 0.16, 0.06, 0.14),
        // Wind-pollinated sedge. Not nothing — there is cutting grass and the
        // odd scrubby edge in it — but close to it.
        VegClass::Moorland => (0.80, 0.08, 0.05, 0.12),
        // See `terrain_of_veg`: on land this is a coastal sliver read as
        // pasture, so it flowers like the modest end of one.
        VegClass::Unmapped => (0.46, 0.49, 0.22, 0.44),
    }
}

/// The elevation field a world is cut from. Pulled out so anything that needs
/// to know how high a tile stands *before* world-gen reaches it — the
/// procedural island's town placement, which wants low ground — asks the same
/// field pass 1 does rather than a copy of it that can drift.
fn elevation_fbm(seed: u32) -> Fbm<Perlin> {
    let mut fbm = Fbm::<Perlin>::new(seed);
    fbm.octaves = 4;
    fbm.frequency = 1.0;
    fbm
}

/// Ground height at a tile in metres, as pass 1 would compute it. The noise
/// sources are built once and captured, because building them is far dearer
/// than sampling them.
pub(crate) fn elevation_sampler(seed: u32) -> impl Fn(i32, i32) -> f32 {
    let fbm = elevation_fbm(seed);
    move |x: i32, y: i32| {
        let raw = fbm.get([x as f64 * ELEV_SCALE, y as f64 * ELEV_SCALE]);
        ((raw + 1.0) * 0.5).clamp(0.0, 1.0) as f32 * ELEV_FULL_SCALE_M
    }
}

/// The baked layers the real island is built from. All `None` on the
/// procedural map, which invents its own ground out of noise.
///
/// Gathered into one struct rather than passed as six options because they
/// arrive and are read together, and because the elevation plane is *not* a
/// slice: it is a zlib stream decoded a band at a time, so it has to be owned
/// and moved in (see [`tasmania::ElevPlane`]).
#[derive(Default)]
struct Layers<'a> {
    land: Option<&'a [bool]>,
    water: Option<&'a [bool]>,
    creek: Option<&'a [bool]>,
    veg: Option<&'a tasmania::Layer>,
    elev: Option<tasmania::ElevPlane>,
}

/// Positional (RNG-free) result of world-gen's parallel pass 1 for one tile:
/// its terrain, vegetation, elevation in metres, bloom-field strength and any
/// named-landmark plot.
/// Pass 2 walks these in order to add forage, keeping RNG draws deterministic.
#[derive(Clone, Copy)]
struct TilePlan {
    terrain: Terrain,
    veg: VegClass,
    drinkable: bool,
    elevation: f32,
    bloom: f32,
    /// The moisture field, 0..1. It used to pick the terrain class and no
    /// longer does — the island's geography comes from TASVEG now, not from a
    /// seed — but it is still what gives a seed its own country *within* a
    /// class: a wet gully carries a thicker patch than the dry spur beside it,
    /// and two seeds put those in different places.
    moist: f32,
    landmark: Option<Plot>,
    /// How built-up the tile is, if it is built up at all.
    ///
    /// Kept beside the terrain rather than folded into it. Pass 2 branches on
    /// `terrain`, and [`World::site_plants`] reads the *stored* tile back to
    /// decide whether a site wants a tree; if a town could turn a Forest tile
    /// into [`Terrain::Town`] the two would disagree and every flowering site
    /// on the island would move. So the flowering decision is taken on the
    /// base terrain exactly as it was before towns existed, and the town is
    /// only written out for display.
    urban: Option<UrbanClass>,
}

/// A deterministic per-tile seed for the seasonal flora pass, mixing the world
/// seed with the tile index so each flowering tile draws its own stable plant
/// set (and the same one every year).
fn tile_flora_seed(seed: u32, i: u32) -> u64 {
    (seed as u64).wrapping_mul(0x9E3779B97F4A7C15) ^ (i as u64).wrapping_mul(0xD1B54A32D192ED03)
}

/// A patch's total floral yield, in store units, from the share of the tile
/// its plants cover.
///
/// The 20..80 band is a tuning figure rather than a measured one — it is what
/// makes a well-covered tile worth a few foragers' days — but it is a band of
/// *units*, and a unit shrinks as the comb scale rises, so it is converted
/// through [`store_units`] (L1). Without that a finer comb would quietly
/// starve the island: the same tile would offer a quarter of the nectar while
/// the bees went on eating the same honey.
pub(crate) fn patch_cap(density: f32) -> f32 {
    store_units(20.0 + density * 60.0)
}

/// Re-dress an existing patch as a different species for the new season,
/// keeping its flower `density` (the tile's coverage) but recomputing its
/// capacities, colour and stores for the new plant. Capacities are drawn from a
/// per-(tile, species) seed so a given tile's leatherwood (say) is the same
/// size every summer.
fn reseat_patch(f: &mut FlowerPatch, seed: u32, i: u32, species: Species, t: f32) {
    let cap = patch_cap(f.density);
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
    let cap = patch_cap(density);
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
    // Nobody has foraged a new island, so the patch stands at full capacity
    // and the first settle lays it exactly onto the day's ceiling (see
    // `World::lay_patch`). It used to start at a random 30-80% instead, which
    // left every site on the island regrowing for the first three days. The
    // two draws that set those levels are still taken, so every later draw --
    // and with it the world a seed builds -- is unchanged.
    let _ = rng.random_range(0.3..0.8f32);
    let _ = rng.random_range(0.3..0.8f32);
    FlowerPatch {
        species,
        density,
        pollen_ratio,
        nectar: max_nectar,
        max_nectar,
        pollen: max_pollen,
        max_pollen,
        color,
        regrowing: true,
        forced_bloom: false,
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

    /// `flora_near` finds exactly the flowering tiles of the hex disc, odd
    /// and even columns alike and clipped at the map's edges.
    #[test]
    fn flora_near_is_the_flowering_part_of_the_disc() {
        let mut rng = StdRng::seed_from_u64(3);
        let world = World::tasmania(3, &mut rng);
        let site = |n: usize| {
            let i = world.flora_sites[n * world.flora_sites.len() / 3] as i32;
            (i % world.w, i / world.w)
        };
        let (a, b) = (site(1), site(2));
        let odd = (a.0 | 1, a.1);
        let edge = (world.w - 2, 1);
        for &(pos, r) in &[(a, 16), (b, 5), (odd, 7), ((0, 0), 9), (edge, 12)] {
            let mut want: Vec<_> = crate::sim::hex::disc(pos.0, pos.1, r)
                .into_iter()
                .filter(|&(x, y)| world.flowers(x, y).is_some())
                .collect();
            let mut got = world.flora_near(pos, r);
            want.sort_unstable_by_key(|&(x, y)| (y, x));
            got.sort_unstable_by_key(|&(x, y)| (y, x));
            assert!(!want.is_empty() || r > 8, "{pos:?} has flowers to find");
            assert_eq!(got, want, "{pos:?} r{r}");
        }
        // And on a map in bloom from edge to edge, every tile of the disc.
        let mut full = world.clone();
        let patch = *world.flora.iter().flatten().next().unwrap();
        full.flora_sites = (0..(full.w * full.h) as u32).collect();
        full.flora = vec![Some(patch); full.flora_sites.len()];
        full.reindex_flora();
        for &(pos, r) in &[(a, 16), (odd, 7), (edge, 12)] {
            let mut want = crate::sim::hex::disc(pos.0, pos.1, r);
            want.retain(|&(x, y)| full.idx(x, y).is_some());
            let mut got = full.flora_near(pos, r);
            want.sort_unstable_by_key(|&(x, y)| (y, x));
            got.sort_unstable_by_key(|&(x, y)| (y, x));
            assert_eq!(got, want, "in bloom {pos:?} r{r}");
        }
    }

    /// A fresh island has no regrowth owing.
    ///
    /// Nobody has foraged a new world, so every patch should already stand at
    /// its seasonal ceiling. Patches used to be laid down at a random 30–80% of
    /// full capacity instead. That put every site on the island on the
    /// regrowth queue, and the first three game-days spent about 570 ms
    /// relaxing all of them up to where they should have started (ROADMAP §3,
    /// "loose end"). Measured as work rather than time: the number of patch
    /// steps the queue takes over those three days.
    #[test]
    fn a_fresh_island_has_nothing_to_regrow() {
        use crate::sim::time::Clock;
        let mut rng = StdRng::seed_from_u64(5);
        let mut world = World::tasmania(5, &mut rng);
        let mut clock = Clock::new();
        let sites = world.flora_sites.len();
        let mut steps = 0usize;
        let end = clock.tick + 3 * crate::sim::time::TICKS_PER_DAY;
        while clock.tick < end {
            if clock.tick.is_multiple_of(25) {
                world.settle_flora(clock.total_days());
                steps += world.active.len();
            }
            world.regenerate(&clock);
            clock.tick += 1;
        }
        println!("{sites} sites, {steps} patch steps over three days");
        assert!(
            steps < sites / 10,
            "a world nobody has foraged spent {steps} patch steps regrowing ({sites} sites)"
        );
    }

    use crate::sim::flora::month_day;
    use crate::sim::time::{Clock, DAYS_PER_MONTH, TICKS_PER_DAY};
    use rand::{SeedableRng, rngs::StdRng};

    /// A hash of a world's flowering-site index, which is the positional key a
    /// save's forage block is written against.
    fn flora_sites_hash(sites: &[u32]) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for &i in sites {
            for b in i.to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        h
    }

    #[test]
    #[ignore = "scaffolding; records the golden Tasmania flora-site numbers"]
    fn record_golden() {
        for seed in [3u32, 7, 42] {
            let w = World::from_seed(seed, MapKind::Tasmania);
            println!(
                "({seed}, {}, {:#018x}) fp {:#018x} flora {:#018x} head {:?} tail {:?}",
                w.flora_sites.len(),
                flora_sites_hash(&w.flora_sites),
                flora_site_fingerprint(&w),
                flora_fingerprint(&w),
                &w.flora_sites[..4],
                &w.flora_sites[w.flora_sites.len() - 4..]
            );
        }
    }

    #[test]
    fn flora_sites_are_unchanged_by_towns() {
        // **These are golden values, re-recorded during S12 Phase B.**
        // `flora_sites` is the positional key every saved forage level is
        // written against, so a change here does not fail a test so much as
        // invalidate every player save. They moved once, deliberately and with
        // the owner's ruling, when the island stopped being made of noise and
        // started being made of TASVEG: terrain changed on nearly every tile,
        // so nothing could have preserved them. That exemption was for that
        // package and does not generalise. If this breaks now, the urban
        // overlay has moved pass 2's RNG draws — which is the one thing it may
        // not do — and the fix is to put them back, not to re-record.
        //
        // Restated once, at the end of S12 Phase B and not before: 801,327 ->
        // 817,026 on seed 3, a rise of 1.96%. Terrain moved on nearly every
        // tile — forest alone went from 14.9% of land to 53.2% — and the bloom
        // rules the sites come from are now keyed on vegetation rather than on
        // terrain, so no discipline about RNG draw order could have held these
        // still. The draw-order exemption was granted for this package only.
        //
        // Restated a second time when The Neck was bridged. That added 49 land
        // hexes between North and South Bruny, which is a hundred-thousandth
        // of the island, but pass 2 walks the grid in order and draws as it
        // goes, so 49 new tiles shift every draw after them: seed 3 holds at
        // 817,026 sites by coincidence, seed 7 falls 6 to 818,284 and seed 42
        // rises 28 to 814,780. A land-mask change cannot be absorbed by draw
        // order and these numbers are the price of it.
        //
        // Restated a third time when the coastline was re-cut from the
        // OpenStreetMap coastline instead of Natural Earth's 1:10m land
        // polygons, for the same reason and on a far larger scale: 656 hexes
        // net changed sides island-wide (2,633,487 land hexes to 2,632,831),
        // and every one of them moves every pass-2 draw after it. Seed 3 goes
        // 817,026 -> 817,740, seed 7 818,284 -> 821,450, seed 42 814,780 ->
        // 815,286. The procedural records below did **not** move, and that is
        // the thing worth checking: the Tasmania mask must not leak into the
        // map that is made of noise.
        for (seed, len, hash) in [
            (3u32, 817_740usize, 0x1be6_7a8d_8b7b_85d6u64),
            (7, 821_450, 0x4d4d_aac4_0e74_ec9b),
            (42, 815_286, 0x0ca8_e151_b985_4cbc),
        ] {
            let world = World::from_seed(seed, MapKind::Tasmania);
            assert_eq!(world.flora_sites.len(), len, "Tasmania seed {seed}");
            assert_eq!(
                flora_sites_hash(&world.flora_sites),
                hash,
                "Tasmania seed {seed}"
            );
        }
        for (seed, w, h, len, hash) in [
            (12u32, 60i32, 40i32, 1_276usize, 0x7bf6_6490_61cb_e7f5u64),
            (12, 240, 160, 12_619, 0x11c9_a1d0_bac6_3adf),
            (13, 240, 160, 10_689, 0x9615_2507_023a_4909),
        ] {
            let world = World::from_seed(seed, MapKind::Procedural { w, h });
            assert_eq!(world.flora_sites.len(), len, "procedural seed {seed}");
            assert_eq!(
                flora_sites_hash(&world.flora_sites),
                hash,
                "procedural seed {seed}"
            );
        }
    }

    #[test]
    fn the_urban_overlay_never_takes_forest_or_water() {
        // The invariant the whole seam rests on. `World::site_plants` reads
        // `want_tree` off the *stored* tile while world-gen read it off the
        // plan, so a Forest tile that came out as a town would make the two
        // disagree and shift the island's flowers. Water matters for a
        // different reason: it is what the colony drinks.
        let world = World::from_seed(7, MapKind::Tasmania);
        let (mut forest, mut water, mut town) = (0u32, 0u32, 0u32);
        for (x, y, tile) in world.tiles() {
            if urban_at(world.seed, x, y).is_none() {
                continue;
            }
            match tile.terrain {
                Terrain::Forest => forest += 1,
                Terrain::Water => water += 1,
                Terrain::Town => town += 1,
                // Moorland is left standing for the same reason forest is:
                // the overlay only takes `Grass | Meadow | Hill`, and S12 gave
                // buttongrass its own terrain rather than reading it as open
                // ground. It is a handful of tiles where a footprint happens
                // to clip a moor edge, and the invariant is unaffected —
                // `want_tree` is false either way.
                Terrain::Moor => {}
                // Nothing else can survive inside a footprint: open ground is
                // what the overlay is for.
                other => panic!("({x}, {y}) is in a town but reads as {other:?}"),
            }
        }
        assert!(town > 0, "the island has no town tiles at all");
        assert!(forest > 0, "no bush left standing inside a town");
        assert!(water > 0, "no water left inside a town");
        // And the water is exactly the water that was baked, not what is left
        // of it: every tile the masks call wet is still wet.
        let land = super::super::tasmania::land_mask();
        let wet = super::super::tasmania::water_mask();
        for (x, y, tile) in world.tiles() {
            let i = (y * world.w + x) as usize;
            if land[i] && !wet[i] {
                continue;
            }
            assert_eq!(
                tile.terrain,
                Terrain::Water,
                "({x}, {y}) was baked as water and is now {:?}",
                tile.terrain
            );
        }
    }

    #[test]
    fn a_tree_still_only_grows_where_the_stored_map_says_forest() {
        // The other half of the same invariant, caught from the flora side: a
        // tree is planted when *pass 2* sees Forest, and re-planted each month
        // when `site_plants` sees Forest on the stored tile. If the overlay had
        // written a town over woodland, the two would part company here.
        for (seed, w, h) in [(12u32, 240i32, 160i32), (13, 240, 160)] {
            let world = World::from_seed(seed, MapKind::Procedural { w, h });
            for (&i, patch) in world.flora_sites.iter().zip(world.flora.iter()) {
                let Some(patch) = patch else { continue };
                let (x, y) = (i as i32 % world.w, i as i32 / world.w);
                let terrain = world.get(x, y).unwrap().terrain;
                assert_eq!(
                    matches!(patch.species.form(), super::super::flora::GrowthForm::Tree),
                    matches!(terrain, Terrain::Forest),
                    "({x}, {y}) is {terrain:?} and grows {:?}",
                    patch.species
                );
            }
        }
    }

    #[test]
    fn a_town_is_laid_over_open_ground_and_is_not_saved() {
        // Towns are derived at world-gen from the seed and the tile, so a world
        // rebuilt from its seed has them in the same places without any of it
        // being written down.
        let a = World::from_seed(12, MapKind::Procedural { w: 60, h: 40 });
        let b = World::from_seed(12, MapKind::Procedural { w: 60, h: 40 });
        let towns = |w: &World| -> Vec<(i32, i32)> {
            w.tiles()
                .filter(|(_, _, t)| t.terrain == Terrain::Town)
                .map(|(x, y, _)| (x, y))
                .collect()
        };
        let built = towns(&a);
        assert!(!built.is_empty(), "the procedural island has no town");
        assert_eq!(built, towns(&b), "towns must fall out of the seed alone");
        for &(x, y) in &built {
            assert!(urban_at(a.seed, x, y).is_some(), "({x}, {y}) is not urban");
        }
    }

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
            let mut w = World::flat(1, 1, Terrain::Meadow, 800.0);
            w.set_all_explored(true);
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
            let mut w = World::flat(1, 1, Terrain::Meadow, 800.0);
            w.seed = 9;
            w.set_all_explored(true);
            w.set_flowers(0, 0, patch);
            w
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

    /// A tile is 8 bytes and must stay 8 bytes. There are 7.26M of them on the
    /// real island, so a ninth byte is another 7.26 MB of resident memory and —
    /// worse — a 16-byte stride that halves how many tiles a cache line holds
    /// on every full-grid walk. Vegetation and the drinkable flag went into the
    /// three bytes `f32` alignment was already wasting after the terrain byte,
    /// which is why they were free.
    #[test]
    fn a_tile_still_fits_in_eight_bytes() {
        assert_eq!(
            std::mem::size_of::<Tile>(),
            8,
            "Tile has outgrown its padding"
        );
        assert_eq!(std::mem::align_of::<Tile>(), 4);
    }

    /// The point of the test map: every scene is one click away. That means
    /// one tile of every terrain (which is what reaches the scenes drawn from
    /// terrain alone) and one patch of every species (which is what reaches
    /// every growth form and every blossom).
    ///
    /// This used to sweep [`World::TEST_TERRAINS`], which is the very table
    /// the map is painted from, so it asserted that what was laid out was laid
    /// out and could not fail however many variants [`Terrain`] grew. It
    /// sweeps [`Terrain::ALL`] now, so a new variant that nobody adds to the
    /// test map fails here rather than leaving a scene unreachable.
    #[test]
    fn the_test_map_holds_one_tile_of_every_kind() {
        let mut rng = StdRng::seed_from_u64(4);
        let w = World::test_map(4, &mut rng);

        for t in Terrain::ALL {
            assert!(
                w.tiles_in(0, 0, w.w, w.h)
                    .any(|(_, _, tile)| tile.terrain == t),
                "the test map is missing {t:?}, so its scene cannot be reached"
            );
        }
        let grown: Vec<Species> = w.flora.iter().flatten().map(|f| f.species).collect();
        for s in Species::ALL {
            assert!(
                grown.contains(&s),
                "the test map is missing {s:?}, so its blossom cannot be checked"
            );
        }
        assert_eq!(
            grown.len(),
            Species::ALL.len(),
            "the test map should hold exactly one patch per species"
        );
        // A bare tile of each terrain, with no flowers on it, is the only way
        // to reach the no-flower scenes -- open water above all.
        assert!(
            w.flowers(3, 4).is_none(),
            "the bare water tile must stay bare"
        );
    }

    /// The test map's mountains are there to test the relief shading, so
    /// they must hold a real cliff: a kilometre between neighbouring tiles.
    #[test]
    fn the_test_map_has_a_cliff() {
        let mut rng = StdRng::seed_from_u64(4);
        let w = World::test_map(4, &mut rng);
        let mut drop = 0.0f32;
        for (x, y, t) in w.tiles_in(0, 0, w.w, w.h) {
            if let Some(n) = w.get(x, y + 1)
                && t.terrain != Terrain::Water
                && n.terrain != Terrain::Water
            {
                drop = drop.max((t.elevation - n.elevation).abs());
            }
        }
        assert!(drop >= 1000.0, "the steepest step is only {drop} m");
    }

    /// The test map is a viewer, so every species has to be showing its
    /// blossom in every month -- including the winter-flowering ones, and
    /// including the many that would be standing bare in July on the island.
    #[test]
    fn the_test_map_is_in_blossom_in_every_month() {
        let mut rng = StdRng::seed_from_u64(4);
        let mut w = World::test_map(4, &mut rng);

        for day in 0..=370 {
            w.settle_flora(day);
            let month = Month::from_index(day / 30);
            for (n, f) in w.flora.iter().enumerate() {
                let f = f.as_ref().expect("every test-map site carries a patch");
                assert!(
                    f.in_bloom(month),
                    "{:?} is out of blossom on day {day} ({month:?}), so its \
                     flowering scene cannot be checked",
                    f.species
                );
                // Not "has nectar and pollen": some species honestly offer
                // only one. Poppy, for instance, is a pollen flower with
                // next to no nectar, so its nectar ceiling is near zero and
                // always will be. The property that matters is that each
                // patch sits at whatever its own full ceiling is, rather
                // than being wound down by the season.
                let (want_n, want_p) = f.targets(day_coord(day));
                assert!(
                    f.nectar >= want_n * 0.99 && f.pollen >= want_p * 0.99,
                    "{:?} was wound down by the season on day {day}: \
                     nectar {:.2}/{want_n:.2}, pollen {:.2}/{want_p:.2}",
                    f.species,
                    f.nectar,
                    f.pollen
                );
                let _ = n;
            }
        }
    }

    /// The layout has to survive the calendar. The monthly reseat re-picks
    /// each tile's plants from its region menu, which would scramble a
    /// hand-laid map within a game-month; `test_map` pre-fills the plan to
    /// stop it. Walk a full year and check nothing moved.
    #[test]
    fn the_test_map_keeps_its_species_all_year() {
        let mut rng = StdRng::seed_from_u64(4);
        let mut w = World::test_map(4, &mut rng);
        let before: Vec<(u32, Species)> = w
            .flora_sites
            .iter()
            .zip(w.flora.iter())
            .filter_map(|(i, f)| f.as_ref().map(|f| (*i, f.species)))
            .collect();

        for day in 0..=370 {
            w.settle_flora(day);
        }

        let after: Vec<(u32, Species)> = w
            .flora_sites
            .iter()
            .zip(w.flora.iter())
            .filter_map(|(i, f)| f.as_ref().map(|f| (*i, f.species)))
            .collect();
        assert_eq!(
            before, after,
            "a year of reseating moved the test map's species around"
        );
    }

    /// Saves store the map kind and seed rather than the grid, so the test map
    /// has to come back byte-for-byte from `from_seed` like any other.
    #[test]
    fn the_test_map_rebuilds_from_its_seed() {
        let a = World::from_seed(11, MapKind::TestMap);
        let b = World::from_seed(11, MapKind::TestMap);
        assert_eq!(a.hive_pos, b.hive_pos);
        let species =
            |w: &World| -> Vec<Species> { w.flora.iter().flatten().map(|f| f.species).collect() };
        assert_eq!(species(&a), species(&b));
        assert!(
            a.explored(a.hive_pos.0, a.hive_pos.1),
            "the test map should start explored, so a scene is one click away"
        );
        assert!(
            a.nearest_water(a.hive_pos).is_some(),
            "the hive needs water within reach"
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
        let mut world = World::flat(1, 1, Terrain::Meadow, 800.0);
        world.seed = 5;
        world.set_all_explored(true);
        world.set_flowers(0, 0, patch);
        world.regenerate(&Clock {
            tick: 40 * TICKS_PER_DAY,
        });
        assert!((world.flowers_at(0).copied().unwrap().density - density).abs() < 1e-6);
    }

    /// A hand-built single-patch world, indexed so regeneration can find it.
    fn one_patch_world(species: Species) -> World {
        let mut r = StdRng::seed_from_u64(7);
        let patch = make_patch(&mut r, species, 0.85, 0.86);
        let mut w = World::flat(1, 1, Terrain::Meadow, 800.0);
        w.set_all_explored(true);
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

        // The draws sit well clear of `REST_TOLERANCE`. A patch at rest that
        // loses less than about half a percent of its capacity a step is snapped
        // back to its ceiling, so a draw of 0.005 of the ceiling read as no draw
        // at all once patches began life at rest rather than part-stocked.
        let idle = settle(0.0);
        let light = settle(0.02);
        let heavy = settle(0.06);

        assert!(idle > 0.95, "an unworked patch sits at its bloom ceiling");
        // The margin here used to be 0.95, which was *exactly* the equilibrium
        // the old draw of 0.005 settled at: regrowth closes a tenth of the gap each step,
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
        for ((_, _, ta), (_, _, tb)) in a.tiles().zip(b.tiles()) {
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
        // people actually play.
        //
        // Re-recorded during S12 Phase B. The procedural record above is still
        // the untouched original; this one could not be, because the real
        // island's terrain now comes from TASVEG rather than from noise and so
        // moved on nearly every tile. Old saves therefore come back with their
        // forage levels laid against the wrong tiles, which the owner accepted
        // as the price; `SAVE_VERSION` was bumped rather than migrated.
        //
        // Deliberately keyed on the site list alone and not on what is growing
        // there: this package rewrote Tasmania's region menus, so the species
        // on a given tile have changed on purpose. What may never change is
        // which tiles are flowering tiles, and in what order. World-gen's
        // second pass walks every tile and makes the same draws whatever
        // species the menu hands back, which is why the one is free and the
        // other is not.
        let a = World::from_seed(3, MapKind::Tasmania);
        assert_eq!(a.flora_sites.len(), 817_740);
        assert_eq!(&a.flora_sites[..4], &[2014, 2016, 2018, 4686]);
        assert_eq!(
            &a.flora_sites[a.flora_sites.len() - 4..],
            &[7_100_963, 7_111_630, 7_239_855, 7_242_526]
        );
        assert_eq!(flora_site_fingerprint(&a), 0x434f_807a_a008_0bb5);

        let b = World::from_seed(42, MapKind::Tasmania);
        assert_eq!(b.flora_sites.len(), 815_286);
        assert_eq!(&b.flora_sites[..4], &[2013, 2014, 4683, 136_309]);
        assert_eq!(flora_site_fingerprint(&b), 0x97f6_8172_123f_621d);

        // The site list is what a save is keyed on, but the RNG stream that
        // fills it is what decides every patch's size, and a change there would
        // be just as silent. These cover both: species, density and both
        // capacities for all 1.45M patches across the two seeds, in order.
        // Restated twice during S12 Phase B, and the two restatements mean
        // different things. Stage 4 cut terrain from TASVEG instead of from
        // Perlin noise, which moved *which* tiles flower and so moved the
        // site lists and both fingerprints together. Stage 7 then moved the
        // menus from `Region` to `VegClass`, which changes what grows on a
        // site without changing which sites there are: the site lists and
        // `flora_site_fingerprint` above are byte-identical across that
        // change, and only these two moved. That is the separation the
        // comment at the head of this test claims, now demonstrated rather
        // than asserted.
        //
        // Both moved a third time when The Neck was bridged, along with the
        // site lists: 49 hexes that were open water became land, and pass 2
        // draws tile by tile in grid order, so everything after Bruny shifts.
        // Seed 3 keeps its count and seed 42 gains 28 sites.
        //
        // And a fourth time when the coastline moved to OpenStreetMap. The
        // tail of seed 3's site list is the clearest sign of what changed:
        // it used to end at index 7,074,584 and now ends at 7,242,526, which
        // is further down the grid — the Derwent above Dowsing Point stopped
        // being dry land, and the last flowering tiles of the island are no
        // longer where they were.
        //
        // And a fifth time when towns got a flora menu of their own. This is
        // the cleanest example yet of the separation this test is built
        // around, and it is worth stating what was measured. Giving
        // `Terrain::Town` the [`town_menu`] changes what grows on a town hex
        // and therefore that patch's capacities, so these two moved; it
        // changes no RNG draw anywhere, because pass 2 draws the roll before
        // it asks the menu anything, so the site lists above and
        // `flora_site_fingerprint` are byte-identical across it and were
        // checked to be. Nothing was re-recorded except the two lines below.
        //
        // No save migration: a save stores each patch's forage as a fraction
        // of that patch's own seasonal target (`app::pack_forage`), not as an
        // absolute, and `apply_forage` multiplies it back out against
        // whatever capacity the regenerated patch now has. A patch that
        // changes species therefore comes back at the same *proportion* of
        // full that it was saved at. The only thing that could corrupt a save
        // is the length or order of `flora_sites`, which is what the asserts
        // above exist for and which did not move.
        assert_eq!(flora_fingerprint(&a), 0xafb6_d089_1168_85ef);
        assert_eq!(flora_fingerprint(&b), 0x8267_c227_8a81_1f4c);
    }

    #[test]
    fn different_seeds_still_grow_different_islands() {
        // Seed variation is a feature: a new game has to be a new landscape.
        let a = World::from_seed(12, MapKind::Procedural { w: 240, h: 160 });
        let b = World::from_seed(13, MapKind::Procedural { w: 240, h: 160 });
        assert_ne!(a.flora_sites, b.flora_sites);
        assert!(
            a.tiles()
                .zip(b.tiles())
                .filter(|((_, _, x), (_, _, y))| x.terrain != y.terrain)
                .count()
                > a.tile_count() / 20,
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
    /// with this everywhere, so it is kept here as the reference — which means
    /// it has to carry the same `Water || drinkable` predicate, or the two
    /// disagree for a reason that has nothing to do with the search order the
    /// test exists to check.
    fn nearest_water_by_scan(world: &World, from: (i32, i32)) -> Option<(i32, i32)> {
        let origin = hex::center(from.0, from.1);
        let mut best: Option<((i32, i32), f32)> = None;
        for y in 0..world.h {
            for x in 0..world.w {
                if world
                    .get(x, y)
                    .map(|t| t.terrain == Terrain::Water || t.drinkable)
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
        world.repaint_tiles(|t| t.terrain = Terrain::Grass);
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
        world.repaint_tiles(|t| t.terrain = Terrain::Grass);
        assert_eq!(world.nearest_water((5, 5)), None);
    }

    #[test]
    fn the_open_sea_is_read_from_nowhere_and_costs_nothing_to_keep() {
        // The island is a sixth of its bounding rectangle. Every coordinate
        // still answers — the sea is synthesised, not stored — and the chunks
        // the sea would have filled are never allocated.
        let mut rng = StdRng::seed_from_u64(42);
        let world = World::tasmania(42, &mut rng);

        // Corners and mid-edges: all deep ocean on this map.
        for &(x, y) in &[
            (0, 0),
            (world.w - 1, 0),
            (0, world.h - 1),
            (world.w - 1, world.h - 1),
            (world.w / 2, 0),
        ] {
            let t = world.get(x, y).expect("every in-bounds tile reads");
            assert_eq!(t.terrain, Terrain::Water, "open sea at ({x},{y})");
            assert_eq!(t.elevation, 0.0, "open sea sits at sea level at ({x},{y})");
        }

        // Land still reads as land, and the hive is standing on some.
        let (hx, hy) = world.hive_pos;
        assert_ne!(
            world.get(hx, hy).unwrap().terrain,
            Terrain::Water,
            "the hive is not afloat"
        );

        // Inland fresh water is *on* the land mask, so it is stored like any
        // other tile rather than being synthesised away.
        let lake = world
            .tiles()
            .find(|&(x, y, t)| {
                t.terrain == Terrain::Water
                    && (x > 0 && y > 0 && x < world.w - 1 && y < world.h - 1)
                    && world.get(x - 1, y).unwrap().terrain != Terrain::Water
            })
            .map(|(x, y, _)| (x, y));
        assert!(
            lake.is_some(),
            "the baked rivers and lakes must survive as stored tiles"
        );

        let (used, total) = world.chunk_use();
        let saved = 1.0 - used as f64 / total as f64;
        assert!(
            (0.50..0.70).contains(&saved),
            "about three fifths of the rectangle should go unstored, got {:.1}% \
             ({used} of {total} chunks)",
            saved * 100.0
        );
    }

    #[test]
    fn a_coordinate_off_the_map_has_no_tile_at_all() {
        // Absent chunks read as sea, but that must not swallow the bounds
        // check: off the rectangle there is still nothing there.
        let world = World::from_seed(12, MapKind::Procedural { w: 30, h: 20 });
        for &(x, y) in &[(-1, 0), (0, -1), (30, 0), (0, 20), (-5, -5), (999, 999)] {
            assert!(world.get(x, y).is_none(), "({x},{y}) is off the map");
            assert!(world.idx(x, y).is_none(), "({x},{y}) has no index");
        }
        assert!(world.get(29, 19).is_some(), "the far corner is on the map");
    }

    #[test]
    fn revealing_a_stretch_of_open_sea_survives_the_save_format() {
        // Fog used to live on the tile, so sea tiles had somewhere to keep it.
        // Now it is a bitset beside the grid, and the bits it hands the save
        // are the save's own packing — including over water nothing stores.
        let mut rng = StdRng::seed_from_u64(42);
        let mut world = World::tasmania(42, &mut rng);
        assert_eq!(
            world.get(0, 0).unwrap().terrain,
            Terrain::Water,
            "the test wants a corner of open sea"
        );
        assert!(!world.explored(0, 0));
        for y in 0..4 {
            for x in 0..4 {
                world.reveal(x, y);
            }
        }
        assert!(world.explored(0, 0), "open sea can be scouted");
        let seen: Vec<(i32, i32)> = world
            .tiles_in(0, 0, 8, 8)
            .filter(|&(x, y, _)| world.explored(x, y))
            .map(|(x, y, _)| (x, y))
            .collect();
        assert!(!seen.is_empty());

        let bits = world.fog_bits().to_vec();
        let mut rng = StdRng::seed_from_u64(42);
        let mut loaded = World::tasmania(42, &mut rng);
        loaded.set_fog_bits(&bits);
        assert_eq!(loaded.explored_count(), world.explored_count());
        for (x, y) in seen {
            assert!(loaded.explored(x, y), "({x},{y}) came back unexplored");
        }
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

    /// The real island, built once and shared. Six of the S12 landscape tests
    /// want the whole map and nothing else; building it is ten seconds of a
    /// debug run each, so they build it between them rather than each.
    fn island() -> &'static World {
        use std::sync::OnceLock;
        static ISLAND: OnceLock<World> = OnceLock::new();
        ISLAND.get_or_init(|| World::from_seed(3, MapKind::Tasmania))
    }

    /// Every land hex of the real island, as (x, y, tile).
    fn island_land() -> impl Iterator<Item = (i32, i32, &'static Tile)> {
        let w = island();
        let mask = tasmania::land_mask();
        let width = w.w as usize;
        w.tiles_in(0, 0, w.w, w.h)
            .filter(move |&(x, y, _)| mask[y as usize * width + x as usize])
    }

    #[test]
    fn inland_water_is_a_fortieth_of_the_island_not_a_fourteenth() {
        // Tasmania's real inland fresh water, measured against the same land
        // definition the game uses, is 2.26% of land tiles — confirmed three
        // ways in the S12 Phase A note (§2.5): TASVEG's own areal `OAQ` class,
        // the ABS land-and-water areas, and a hand count of the named lakes.
        //
        // Both bounds are load-bearing and neither is a style preference. The
        // ceiling caught a real defect: the water mask used to carry the trunk
        // river centrelines, stroked one cell wide and then dilated two cells
        // either side so centre sampling would see them, which drew every
        // river in the state 435 m across and put 7.35% of land under open
        // water. The floor is what stops the opposite failure — a future bake
        // that silently loses the lakes would otherwise sail through a
        // ceiling-only test.
        //
        // The ceiling was 3.5 while the coastline was Natural Earth's, and it
        // was loose on purpose: that coastline left the Derwent above Dowsing
        // Point as dry land, which inflated the land denominator with ground
        // that is really estuary. Re-cutting the coastline from OpenStreetMap
        // took the figure from 3.172% to **2.972%** of 2,632,831 land hexes,
        // so the ceiling comes down to 3.2. That is 0.23 points of headroom
        // above the measured figure, which is more than the 0.20 points this
        // change itself moved it; it is not tightened to the real 2.26%
        // because the map is not there yet and a bound that already fails is
        // not a bound.
        let (mut land, mut wet) = (0u64, 0u64);
        for (_, _, t) in island_land() {
            land += 1;
            if t.terrain == Terrain::Water {
                wet += 1;
            }
        }
        let pct = 100.0 * wet as f64 / land as f64;
        assert!(
            (1.5..=3.2).contains(&pct),
            "inland water is {pct:.2}% of {land} land hexes; the real island is 2.26%"
        );
    }

    #[test]
    fn every_regions_vegetation_is_the_one_tasveg_maps_there() {
        // The point of the whole work package, and the one test that can tell
        // a real landscape from a plausible-looking one. The reference is the
        // per-region tally checked into the S12 Phase A note (§2.4), taken
        // from TASVEG 5.0 directly rather than from this code, and the bound
        // is ±5 percentage points on each class's share of that region's land.
        //
        // This is measured on a *generated* world, after per-seed variation,
        // not on the baked layer — a test of the lookup alone would assert
        // that a table equals itself.
        //
        // The note's table also carries an `unmapped` row for the East Coast
        // (2.6%) and Bass Strait (5.6%). Those are gone here and deliberately
        // not asserted: the bake fills every land cell by nearest neighbour,
        // so `VegClass` is total on land and the holes have been redistributed
        // into the classes around them.
        use super::super::tasmania::Region;
        let want: &[(Region, &[(VegClass, f64)])] = &[
            (
                Region::WestCoast,
                &[
                    (VegClass::Rainforest, 25.9),
                    (VegClass::Moorland, 22.6),
                    (VegClass::WetEucalypt, 17.4),
                    (VegClass::Scrub, 13.1),
                    (VegClass::Modified, 7.6),
                ],
            ),
            (
                Region::Highlands,
                &[
                    (VegClass::DryEucalypt, 29.1),
                    (VegClass::Modified, 17.7),
                    (VegClass::WetEucalypt, 17.5),
                    (VegClass::HighlandTreeless, 10.2),
                    (VegClass::Rainforest, 7.2),
                ],
            ),
            (
                Region::Midlands,
                &[
                    (VegClass::Modified, 32.6),
                    (VegClass::DryEucalypt, 27.3),
                    (VegClass::WetEucalypt, 13.7),
                    (VegClass::Rainforest, 8.6),
                    (VegClass::Moorland, 4.4),
                ],
            ),
            (
                Region::EastCoast,
                &[
                    (VegClass::DryEucalypt, 51.6),
                    (VegClass::Modified, 21.0),
                    (VegClass::WetEucalypt, 10.0),
                    (VegClass::Scrub, 6.4),
                ],
            ),
            (
                Region::South,
                &[
                    (VegClass::WetEucalypt, 23.7),
                    (VegClass::Moorland, 17.5),
                    (VegClass::DryEucalypt, 15.0),
                    (VegClass::Modified, 14.3),
                    (VegClass::Rainforest, 11.6),
                ],
            ),
            (
                Region::BassStrait,
                &[
                    (VegClass::Modified, 42.7),
                    (VegClass::Scrub, 20.4),
                    (VegClass::DryEucalypt, 20.0),
                    (VegClass::NonEucalypt, 5.1),
                ],
            ),
            (
                Region::NorthWest,
                &[
                    (VegClass::Modified, 38.0),
                    (VegClass::WetEucalypt, 18.4),
                    (VegClass::Rainforest, 18.3),
                    (VegClass::DryEucalypt, 12.2),
                    (VegClass::NonEucalypt, 3.3),
                ],
            ),
        ];
        // Keyed by position in `want` rather than by the enums themselves,
        // which are plain data and carry no `Hash`; adding one for a test's
        // convenience would be the tail wagging the dog.
        let mut tally = vec![[0u64; 12]; want.len()];
        let mut land = vec![0u64; want.len()];
        for (x, y, t) in island_land() {
            let r = tasmania::region_of(x, y);
            let Some(i) = want.iter().position(|(w, _)| *w == r) else {
                continue;
            };
            land[i] += 1;
            tally[i][t.veg as usize] += 1;
        }
        for (i, (region, rows)) in want.iter().enumerate() {
            let n = land[i] as f64;
            for (veg, expect) in *rows {
                let got = 100.0 * tally[i][*veg as usize] as f64 / n;
                assert!(
                    (got - expect).abs() <= 5.0,
                    "{} in {}: {got:.1}% against TASVEG's {expect:.1}%",
                    veg.name(),
                    region.name()
                );
            }
        }
    }

    #[test]
    fn the_island_still_flowers_about_as_much_as_it_did() {
        // Terrain now comes from TASVEG rather than from noise, and the bloom
        // rules it feeds are keyed on vegetation rather than on terrain, so
        // there is no reason in principle for the island's total forage to
        // land anywhere near where it was. The band is what keeps a map change
        // from quietly becoming a balance change: 801,327 flowering sites
        // before S12, 817,026 after, which is +1.96%.
        //
        // ±20% is wide, and deliberately so — balance is explicitly deferred
        // (S12 owner ruling), and per-class forage is judged rather than
        // fitted. What is being refused is a doubling, not a few per cent.
        let n = island().flora_sites.len();
        let (lo, hi) = (801_327 * 80 / 100, 801_327 * 120 / 100);
        assert!(
            (lo..=hi).contains(&n),
            "{n} flowering sites against {}..{} around the pre-S12 801,327",
            lo,
            hi
        );
    }

    #[test]
    fn the_rivers_and_lakes_a_tasmanian_could_name_are_all_on_the_map() {
        // Learned the hard way. An aggregate "inland water is 2-3% of land"
        // test passed happily through a bake in which three major estuaries
        // had vanished, because a percentage cannot tell you *which* water it
        // counted. These are named, and they are the ones a player will look
        // for first.
        //
        // The four below the lakes are the estuaries this list used to
        // disclaim. The disclaimer was half wrong, and the correction is
        // worth more than the apology: measured against the built map before
        // anything was changed, Macquarie Harbour, Port Davey and the Derwent
        // at the Tasman Bridge were **already** open water on all 49 hexes of
        // a seven-by-seven window. Only the Derwent above Dowsing Point was
        // dry land, because Natural Earth's estuary ends at -42.780 and the
        // real tidal water runs 5.6 km further north to the Bridgewater
        // causeway. They are all named here now that the land mask is cut
        // from the OpenStreetMap coastline, which carries that reach: at
        // Bridgewater the same window reads 38 wet hexes of 49, against 13
        // before.
        let named: &[(&str, f32, f32)] = &[
            ("the Tamar at Legana", 147.05, -41.34),
            ("the Huon at Huonville", 147.05, -43.03),
            ("the Mersey at Devonport", 146.36, -41.19),
            ("the South Esk at Cataract Gorge", 147.12, -41.44),
            ("Great Lake", 146.74, -41.88),
            ("Lake St Clair", 146.18, -42.10),
            ("Lake Pedder", 146.10, -42.93),
            ("the Derwent at Bridgewater", 147.232, -42.743),
            ("the Derwent at the Tasman Bridge", 147.343, -42.864),
            ("Macquarie Harbour", 145.4, -42.3),
            ("Port Davey", 145.93, -43.33),
        ];
        let w = island();
        for (name, lon, lat) in named {
            // A three-hex window either way: the point is that the water body
            // is there, not that a hand-read coordinate lands on its centre.
            let (cx, cy) = tasmania::tile_of_lonlat(*lon, *lat);
            let found = (-3..=3).any(|dy| {
                (-3..=3).any(|dx| {
                    w.get(cx + dx, cy + dy)
                        .is_some_and(|t| t.terrain == Terrain::Water)
                })
            });
            assert!(found, "{name} is not on the map");
        }
    }

    #[test]
    fn bruny_island_is_one_island_rather_than_two() {
        // The Neck, the sand spit between North and South Bruny, is missing
        // from every coastline this bake has tried — Natural Earth dropped it
        // outright, and OpenStreetMap's draws it too thin to survive an 87 m
        // cell — so the unbridged land mask has Bruny as two separate
        // landmasses with 4.04 km of open water between their closest points
        // — about 23 hexes where there is a road. The bake now
        // bridges it as a deliberate, owner-approved special case for one
        // named landmark (`bridge_the_neck` in `tools/bake_tasmania.py`,
        // which records why it is not a precedent).
        //
        // This asserts the property the owner actually cares about — one
        // island, not two — rather than that a particular tile came out land.
        // Flood-fill over land from Dennes Point at the top of North Bruny and
        // look for Adventure Bay at the bottom of South Bruny, 30 km away
        // down the far side of the spit. If the bridge is ever dropped, or
        // thinned until the hex grid steps over it, the fill stops at the
        // water and this fails.
        let w = island();
        let start = tasmania::tile_of_lonlat(147.357, -43.077); // Dennes Point
        // Adventure Bay township, on the western shore of the bay. The goal
        // used to be 147.3315 -- a coordinate read off the bay itself, which
        // Natural Earth's shoreline sat far enough east of to call land. The
        // OpenStreetMap coastline does not: measured, that hex and all 48
        // round it are open water. The township is land under both masks
        // (Grass under each, measured), is still 30 km from Dennes Point down
        // the far side of The Neck, and is what the test meant all along.
        let goal = tasmania::tile_of_lonlat(147.322, -43.348); // Adventure Bay township
        let land = |p: (i32, i32)| w.get(p.0, p.1).is_some_and(|t| t.terrain != Terrain::Water);
        assert!(land(start), "Dennes Point is not land");
        assert!(land(goal), "Adventure Bay is not land");

        let mut seen = std::collections::HashSet::new();
        let mut queue = std::collections::VecDeque::new();
        seen.insert(start);
        queue.push_back(start);
        while let Some((x, y)) = queue.pop_front() {
            if (x, y) == goal {
                return;
            }
            for (nx, ny) in hex::neighbors(x, y) {
                if land((nx, ny)) && seen.insert((nx, ny)) {
                    queue.push_back((nx, ny));
                }
            }
        }
        panic!(
            "Adventure Bay is not reachable over land from Dennes Point: \
             Bruny is still two islands ({} tiles reached)",
            seen.len()
        );
    }

    #[test]
    fn cataract_gorge_is_still_a_gorge() {
        // The owner named this one, so it is the benchmark the elevation layer
        // is held to. Measured off the Copernicus tile itself along lon
        // 147.1150 from lat -41.4440 to -41.4520, the source pixels read
        // `118 90 55 92 121 81 35 53 79 81` — a rim at 121 m and a floor at
        // 35 m, so 86 m of true depth. (The reviewer, taking the section's
        // first pixel as the rim rather than its fifth, measured 83 m. Both
        // are rim pixels, on opposite shoulders; the 3 m is a choice, not a
        // disagreement.)
        //
        // The shipped layer is hex-native at 16 m steps, which the Phase A
        // spike measured at 96 m retained, or 111% — a gorge can read *deeper*
        // than its source because a stored hex centre may land squarely in the
        // channel where a source pixel straddled it. Across 400 comparable
        // incised sites statewide the median is 100% and the tenth percentile
        // 92%, so this is not one lucky gorge.
        //
        // The bar is 80% of 86 m. That is well clear of what the layer does
        // and well clear of what a coarser grid would do: at 1 km the gorge is
        // invisible, 0 m of 86 m retained.
        let w = island();
        let (x, y0) = tasmania::tile_of_lonlat(147.115, -41.4440);
        let (_, y1) = tasmania::tile_of_lonlat(147.115, -41.4520);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for y in y0.min(y1)..=y0.max(y1) {
            let e = w.get(x, y).unwrap().elevation;
            lo = lo.min(e);
            hi = hi.max(e);
        }
        let depth = hi - lo;
        assert!(
            depth >= 0.8 * 86.0,
            "Cataract Gorge reads {depth:.0} m deep against 86 m of true depth"
        );
    }

    #[test]
    fn a_bee_can_find_a_drink_from_anywhere_on_the_island() {
        // `nearest_water` counts a creek as water, and this is why. S12 split
        // the one baked water grid into open water, which is areal, and the
        // creek network, which is lines; if the search had kept testing
        // `Terrain::Water` alone it would have left the whole dry Midlands and
        // the east coast hinterland with no drink inside a day's flying.
        //
        // Sampled rather than exhaustive: the search is a ring walk and this
        // is a debug build, so 400 scattered land hexes is the most that can
        // be afforded in the default run.
        let w = island();
        let mask = tasmania::land_mask();
        let (mut tested, mut worst) = (0u32, 0f32);
        for n in 0..4_000u32 {
            let x = (n.wrapping_mul(2_654_435_761) % w.w as u32) as i32;
            let y = (n.wrapping_mul(40_503).wrapping_add(7) % w.h as u32) as i32;
            if !mask[y as usize * w.w as usize + x as usize] {
                continue;
            }
            tested += 1;
            let found = w.nearest_water((x, y)).expect("the island has water");
            let d = hex::center(x, y).dist(hex::center(found.0, found.1));
            worst = worst.max(d);
        }
        assert!(tested > 300, "only {tested} of the samples landed on land");
        // 61 hexes measured over a 7,235-hex sample, 99.83% of it inside 50.
        // The bar is set above the measurement rather than at it because this
        // test samples 400 hexes of 2.6M and the true worst is somewhere above
        // what either sample saw; what it is here to catch is the predicate
        // regressing to `Terrain::Water` alone, which takes the worst to 320.
        assert!(
            worst <= 80.0,
            "the driest of {tested} land hexes is {worst:.0} hexes from a drink"
        );
    }

    #[test]
    fn two_seeds_put_their_flowers_in_different_places_inside_the_same_country() {
        // The owner wants seed variation without seed-invented geography. The
        // vegetation, and therefore the terrain, is the real island's and is
        // identical between seeds; what the seed still owns is the bloom field
        // that decides which tiles inside a class actually flower and how
        // thickly. Both halves are asserted here, because either one alone is
        // satisfied by a bug: identical flora would mean the seed had stopped
        // mattering, and differing terrain would mean it had started inventing
        // coastlines.
        let a = World::from_seed(11, MapKind::Tasmania);
        let b = World::from_seed(12, MapKind::Tasmania);
        let mut terrain_differs = 0u64;
        let mut veg_differs = 0u64;
        for y in (0..a.h).step_by(37) {
            for x in (0..a.w).step_by(37) {
                let (ta, tb) = (a.get(x, y).unwrap(), b.get(x, y).unwrap());
                terrain_differs += (ta.terrain != tb.terrain) as u64;
                veg_differs += (ta.veg != tb.veg) as u64;
            }
        }
        assert_eq!(veg_differs, 0, "the seed moved the island's vegetation");
        assert_eq!(terrain_differs, 0, "the seed moved the island's terrain");
        let theirs: std::collections::HashSet<u32> = b.flora_sites.iter().copied().collect();
        let shared = a.flora_sites.iter().filter(|k| theirs.contains(k)).count();
        let overlap = shared as f64 / a.flora_sites.len() as f64;
        assert!(
            overlap < 0.9,
            "two seeds share {:.1}% of their flowering tiles, which is not variation",
            100.0 * overlap
        );
    }

    /// A town hex grows a cottage garden, and nowhere else does.
    ///
    /// Town is the richest forage terrain on the island — 56.3% of its 44,639
    /// hexes carry a patch, against pasture's 55.5% and forest's 25.6% — and
    /// until gardens existed every one of them drew its species from the
    /// grass or meadow underneath, so a town looked and paid exactly like the
    /// paddock it was built on. This asserts the two halves of the fix: that
    /// the town menu reaches town tiles at all, and that it reaches nothing
    /// else.
    #[test]
    fn a_town_hex_grows_a_cottage_garden_and_no_other_hex_does() {
        // `from_seed` leaves `flora_plan` empty on Tasmania, so this needs a
        // mutable world of its own rather than the shared `island()`.
        let mut w = World::from_seed(3, MapKind::Tasmania);
        w.plan_flora();
        let (mut town, mut town_garden, mut stray) = (0u32, 0u32, 0u32);
        for (n, &i) in w.flora_sites.iter().enumerate() {
            let Some(&plan) = w.flora_plan.get(n) else {
                continue;
            };
            let (x, y) = (i as i32 % w.w, i as i32 / w.w);
            let Some(t) = w.get(x, y) else { continue };
            let garden = plan.primary == Species::CottageGarden
                || plan.secondary == Some(Species::CottageGarden);
            if t.terrain == Terrain::Town {
                town += 1;
                town_garden += u32::from(garden);
            } else if garden {
                stray += 1;
            }
        }
        println!("{town_garden} of {town} town patches are gardens, {stray} elsewhere");
        assert!(
            town > 1_000,
            "only {town} flowering town hexes on the island"
        );
        assert_eq!(stray, 0, "{stray} cottage gardens growing outside a town");
        let share = town_garden as f32 / town as f32;
        assert!(
            share > 0.45,
            "only {share:.3} of town patches are gardens; the town menu is \
             not reaching them"
        );
        // The menu is a mix, not a monoculture: a town still has ivy on its
        // walls and clover on its verges, which is what keeps the scene's
        // sixth flower varying from hex to hex.
        assert!(
            share < 0.8,
            "{share:.3} of town patches are gardens, which is the whole town \
             planted with one thing"
        );
    }

    #[test]
    fn leatherwood_is_in_the_rainforest_rather_than_in_a_box_round_the_west() {
        // S12's headline claim, and S7's unfinished business. Until stage 7
        // the menus were keyed on `Region`, so leatherwood could only be
        // "the West Coast region", a lon/lat box that both let it into
        // west-coast pasture and kept it out of the southern and highland
        // rainforest it actually grows in. The menus now key on `VegClass`,
        // so this test asserts the thing the box could not deliver: every
        // leatherwood patch on the island stands on forest vegetation, and
        // the species is present outside the West Coast region.
        // `World::from_seed` leaves `flora_plan` empty on Tasmania; the
        // species are not resolved until something asks. Hence a world of
        // this test's own rather than the shared `island()`, which is
        // immutable.
        let mut w = World::from_seed(3, MapKind::Tasmania);
        w.plan_flora();
        let mut by_veg = [0u32; 12];
        let mut by_region = [0u32; 7];
        let mut total = 0u32;
        for (n, &i) in w.flora_sites.iter().enumerate() {
            let Some(&plan) = w.flora_plan.get(n) else {
                continue;
            };
            if plan.primary != Species::Leatherwood && plan.secondary != Some(Species::Leatherwood)
            {
                continue;
            }
            let (x, y) = (i as i32 % w.w, i as i32 / w.w);
            let Some(t) = w.get(x, y) else { continue };
            total += 1;
            by_veg[t.veg as usize] += 1;
            by_region[tasmania::region_of(x, y) as usize] += 1;
        }
        assert!(
            total > 10_000,
            "only {total} leatherwood patches on the island"
        );
        // Rainforest and wet eucalypt are the only two menus that carry it,
        // so every patch must be on one of them. A patch anywhere else would
        // mean a menu had leaked across classes.
        let in_forest =
            by_veg[VegClass::Rainforest as usize] + by_veg[VegClass::WetEucalypt as usize];
        assert_eq!(
            in_forest,
            total,
            "{} leatherwood patches are not in rainforest or wet eucalypt",
            total - in_forest
        );
        // And it is no longer a west-coast box: the South and the Highlands
        // both carry rainforest, and both must have some.
        for region in [tasmania::Region::South, tasmania::Region::Highlands] {
            assert!(
                by_region[region as usize] > 0,
                "{region:?} has no leatherwood, so this is still a box"
            );
        }
        // The West Coast is still where most of it is, which is the half of
        // S7's rule that was right. Measured on seed 3: 38,487 leatherwood
        // patches, 12,782 of them (33.2%) on the West Coast, then the South
        // 9,014, the North-West 7,401, the Midlands 4,917 and the Highlands
        // 4,373, with none at all on the dry East Coast or in Bass Strait.
        // The assertion is that the West Coast leads rather than that it
        // holds any particular share, because the share is an output of the
        // rainforest's real distribution and would move with a re-bake.
        let west = by_region[tasmania::Region::WestCoast as usize];
        for (n, &count) in by_region.iter().enumerate() {
            assert!(
                n == tasmania::Region::WestCoast as usize || count < west,
                "region {n} has {count} leatherwood against the West Coast's {west}"
            );
        }
    }
}
