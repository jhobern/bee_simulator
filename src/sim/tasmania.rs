//! The baked Tasmania land + water masks.
//!
//! `tasmania_mask.bin.zlib` (land/ocean) and `tasmania_water.bin.zlib` (inland
//! rivers + lakes) are generated offline by `tools/bake_tasmania.py` from Natural Earth's
//! public-domain vectors — `ne_10m_land` for the coastline, plus
//! `ne_10m_rivers_lake_centerlines`, `ne_10m_rivers_australia` and
//! `ne_10m_lakes` for the waterways (see the design doc §11.5). The Central
//! Plateau lake district (Great Lake, Arthurs, St Clair, ...) is missing from
//! Natural Earth 1:10m, so those outlines come from OpenStreetMap
//! (© OpenStreetMap contributors, ODbL — `tools/data/tas_highland_lakes.geojson`,
//! refreshed by `tools/fetch_highland_lakes.sh`). They frame the
//! whole state — the main island plus Bruny in the south and King & Flinders
//! out in Bass Strait — as bit-packed grids, zlib-compressed on disk
//! (`*.bin.zlib`). The compressed bytes are `include_bytes!`'d into the binary
//! and only inflated when this map is actually generated (see
//! [`super::world::World::tasmania`]), then dropped once they've been resampled
//! onto the hex grid. A game on another map never pays to unpack them, the
//! download carries ~180 KB instead of ~3 MB of masks, and nothing here bloats
//! a save.

use serde::{Deserialize, Serialize};

use super::hex;
use super::time::Climate;
use crate::geometry::Vec2;

/// How finely the world grid divides Tasmania, as a multiple of the reference
/// [`BASE_ROWS`] resolution the game's distances were authored against.
///
/// At `2` a hex is roughly 170 m across and the state is about 2670 × 2720
/// hexes. Everything the bees do is measured in hexes, so doubling this halves
/// how far a colony reaches *in kilometres* without touching a single tuning
/// constant: a yard now works a believable few kilometres of country instead of
/// a broad swathe of the island, and there is real room for far-flung apiaries.
/// It costs grid memory (four hexes where there was one) and world-gen time,
/// both of which scale with the square of this number, so raising it further
/// wants a fresh look at those — and at whether the baked masks still hold
/// enough detail to feed it.
pub const TAS_SCALE: i32 = 2;

/// Rows the world grid had when the game's map distances — landmark radii and
/// the like — were first authored. Those are expressed as multiples of
/// [`TAS_SCALE`] against this reference, so changing the grid's fineness moves
/// them with it and a locality keeps its real-world footprint.
const BASE_ROWS: i32 = 1360;

/// Native columns/rows of the baked mask grids. These MUST match the header
/// written into `tasmania_mask.bin.zlib` / `tasmania_water.bin.zlib` (inside
/// the compression); the loaders assert it at load.
///
/// Independent of [`TAS_SCALE`]: the masks are simply the sharpest picture of
/// the coast and waterways we have, resampled onto whatever grid the game
/// wants. They are baked fine enough to stay ahead of it (see
/// `tools/bake_tasmania.py`), so the grid never has to invent detail.
const MASK_COLS: i32 = 4592;
const MASK_ROWS: i32 = 2720;

/// Rows of the playable world grid.
pub const TAS_ROWS: i32 = BASE_ROWS * TAS_SCALE;

/// Columns of the playable world grid, sized so the map covers the *real*
/// ground proportions (see [`WORLD_W`]) rather than the mask's pixel count.
///
/// Hex columns are only [`hex::COL_STEP`] (≈0.866) of a world unit apart, so it
/// takes proportionally more of them to span a given width of world space.
pub const TAS_COLS: i32 = (WORLD_W / hex::COL_STEP) as i32 + 1;

/// Geographic bounding box the grid spans (degrees). Column 0 is the western
/// edge, row 0 the northern edge. Used to map real lat/lon landmark coordinates
/// onto tiles (regions and named flora in later phases).
pub const TAS_N: f32 = -39.5;
pub const TAS_S: f32 = -43.75;
pub const TAS_W: f32 = 143.7;
pub const TAS_E: f32 = 148.5;

/// Kilometres per degree of latitude, and of longitude at the map's mid
/// latitude (≈41.6°S). Checked against `f32::cos` by a test below.
const KM_PER_DEG_LAT: f32 = 110.574;
const KM_PER_DEG_LON: f32 = 83.2126;

/// Ground the bounding box covers, in kilometres: ≈399 km west–east by ≈470 km
/// north–south. Tasmania really is taller than it is wide.
const MAP_W_KM: f32 = (TAS_E - TAS_W) * KM_PER_DEG_LON;
const MAP_H_KM: f32 = (TAS_N - TAS_S) * KM_PER_DEG_LAT;

/// World-space extent of the map. Hexes are regular, so world space has one
/// uniform scale on both axes and the map's proportions must come from the
/// *ground*, not from the mask's pixel counts.
///
/// The baked mask is equirectangular — it spreads degrees evenly over its
/// columns and rows — so at Tasmania's latitude its cells are about twice as
/// tall as they are wide on the ground (≈0.17 km × 0.35 km). Laying one hex per
/// mask cell would therefore stretch the island to nearly twice its true width.
/// So the grid's height sets the scale and the width is derived from the real
/// east–west distance, with the mask resampled to suit on both axes. One world
/// unit — one hex — is ≈0.17 km at `TAS_SCALE == 2`.
const WORLD_H: f32 = TAS_ROWS as f32;
const WORLD_W: f32 = WORLD_H * (MAP_W_KM / MAP_H_KM);

static MASK_ZLIB: &[u8] = include_bytes!("tasmania_mask.bin.zlib");
static WATER_ZLIB: &[u8] = include_bytes!("tasmania_water.bin.zlib");

/// Inflate a zlib-compressed mask asset back to its raw header + bits.
///
/// The masks are mostly long runs of sea or land, so they compress 10–65×;
/// inflating one costs a few milliseconds, which is nothing beside the
/// resampling that follows.
fn inflate(compressed: &[u8]) -> Vec<u8> {
    use std::io::Read;
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(compressed)
        .read_to_end(&mut raw)
        .expect("baked Tasmania mask is not valid zlib");
    raw
}

/// How a hex takes its value from the baked mask underneath it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sample {
    /// The one mask cell the hex's *centre* falls in. Right for the coastline:
    /// a shore stays exactly where it was baked, and neither grows nor shrinks
    /// as the mask's resolution changes.
    Center,
    /// Set if *any* mask cell under the hex's footprint is set. Right for
    /// rivers, which are stroked a single mask cell wide.
    ///
    /// Without this, a mask finer than the grid loses water. Nothing says the
    /// two resolutions must match — the masks are baked as sharp as the source
    /// vectors allow, the grid is sized by [`TAS_SCALE`] — and once the mask is
    /// the finer of the two, centre-sampling steps *over* mask cells. At the
    /// current sizes it visits only every other mask column, so a one-cell-wide
    /// Derwent came out as a dotted line of disconnected puddles: no river to
    /// look at, and no reliable water for a colony to drink from. Reading the
    /// whole footprint keeps thin features intact whatever the two resolutions
    /// are.
    Any,
}

/// Unpack a bit-packed mask asset (shared `MAGIC` + `u16 cols` + `u16 rows`
/// header, then row-major bits, MSB first) and resample it onto the hex grid.
///
/// The mask is stretched over the map's world extent so its non-square cells
/// land on the right ground. Because hexes are laid out in world space —
/// columns [`hex::COL_STEP`] apart, odd columns half a row lower — this is what
/// makes the map's geography agree with the picture the player sees: the hex
/// under a stretch of coast really is the baked coast there, stagger and all.
///
/// Returns a row-major `bool` grid of `TAS_COLS * TAS_ROWS` hexes.
fn unpack_mask(bytes: &[u8], magic: &[u8; 4], sample: Sample) -> Vec<bool> {
    debug_assert_eq!(&bytes[0..4], magic, "bad Tasmania mask magic");
    let cols = u16::from_le_bytes([bytes[4], bytes[5]]) as i32;
    let rows = u16::from_le_bytes([bytes[6], bytes[7]]) as i32;
    debug_assert_eq!(
        (cols, rows),
        (MASK_COLS, MASK_ROWS),
        "mask grid size drifted"
    );
    let bits = &bytes[8..];
    let native_len = (cols * rows) as usize;
    let native: Vec<bool> = (0..native_len)
        .map(|i| (bits[i >> 3] >> (7 - (i & 7))) & 1 == 1)
        .collect();
    // Mask cells per hex on each axis, which is what decides whether sampling
    // the footprint costs anything at all: at parity this is one cell and `Any`
    // is simply `Center`.
    let (px, py) = (cols as f32 / WORLD_W, rows as f32 / WORLD_H);
    let mut out = vec![false; (TAS_COLS * TAS_ROWS) as usize];
    for y in 0..TAS_ROWS {
        for x in 0..TAS_COLS {
            let c = hex::center(x, y);
            let sx = ((c.x * px) as i32).clamp(0, cols - 1);
            let sy = ((c.y * py) as i32).clamp(0, rows - 1);
            let hit = match sample {
                Sample::Center => native[(sy * cols + sx) as usize],
                Sample::Any => {
                    let (x0, y0, x1, y1) = footprint(c, px, py, cols, rows);
                    (y0..=y1).any(|my| (x0..=x1).any(|mx| native[(my * cols + mx) as usize]))
                }
            };
            out[(y * TAS_COLS + x) as usize] = hit;
        }
    }
    out
}

/// The block of mask cells a hex centred at `c` covers, as inclusive
/// `(x0, y0, x1, y1)` bounds. `px`/`py` are mask cells per world unit.
///
/// A hex owns the ground from half a column step either side of its centre and
/// half a row above and below, so consecutive hexes' footprints meet edge to
/// edge: between them they cover every mask cell, and nothing baked into the
/// mask can fall down a gap. Always at least one cell, however coarse the mask.
fn footprint(c: Vec2, px: f32, py: f32, cols: i32, rows: i32) -> (i32, i32, i32, i32) {
    let x0 = (((c.x - hex::COL_STEP * 0.5) * px).floor() as i32).clamp(0, cols - 1);
    let x1 = (((c.x + hex::COL_STEP * 0.5) * px).ceil() as i32 - 1).clamp(x0, cols - 1);
    let y0 = (((c.y - 0.5) * py).floor() as i32).clamp(0, rows - 1);
    let y1 = (((c.y + 0.5) * py).ceil() as i32 - 1).clamp(y0, rows - 1);
    (x0, y0, x1, y1)
}

/// The baked land mask: a row-major `bool` grid of `TAS_COLS * TAS_ROWS` tiles
/// (`true` = land, `false` = open sea).
pub fn land_mask() -> Vec<bool> {
    unpack_mask(&inflate(MASK_ZLIB), b"TASM", Sample::Center)
}

/// The baked inland-water mask (rivers + lakes): a row-major `bool` grid of
/// `TAS_COLS * TAS_ROWS` tiles (`true` = fresh water). These sit *on* land in
/// [`land_mask`] but world-gen paints them as [`super::world::Terrain::Water`]
/// so the Tamar, Derwent and the western lakes read on the map.
pub fn water_mask() -> Vec<bool> {
    unpack_mask(&inflate(WATER_ZLIB), b"TASW", Sample::Any)
}

/// Map a geographic coordinate to its hex on the Tasmania grid, clamped to the
/// grid. Landmark localities are specified in lat/lon (design §11.3); this is
/// how they find their home tile. The lon/lat box is laid over *world space*,
/// then the containing hex is looked up, so a locality lands on the hex drawn
/// over it.
pub fn tile_of_lonlat(lon: f32, lat: f32) -> (i32, i32) {
    let x = (lon - TAS_W) / (TAS_E - TAS_W) * WORLD_W;
    let y = (lat - TAS_N) / (TAS_S - TAS_N) * WORLD_H;
    let (c, r) = hex::hex_at(Vec2::new(x, y));
    (c.clamp(0, TAS_COLS - 1), r.clamp(0, TAS_ROWS - 1))
}

/// The (lon, lat) at the centre of hex `(x, y)` — the inverse of
/// [`tile_of_lonlat`]. Used to look up which climate region a tile falls in.
pub fn lonlat_of_tile(x: i32, y: i32) -> (f32, f32) {
    let c = hex::center(x, y);
    let lon = TAS_W + (TAS_E - TAS_W) * c.x / WORLD_W;
    let lat = TAS_N + (TAS_S - TAS_N) * c.y / WORLD_H;
    (lon, lat)
}

/// Broad climate regions of Tasmania (design §11.2 / §11.4). Boundaries are
/// stylised lon/lat bands rather than real shire lines — enough to give the
/// island distinct local weather without a full climate model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Region {
    /// Wet, cool, cloudy — the west coast and its rainforest.
    WestCoast,
    /// Cold, snowy uplands of the central plateau.
    Highlands,
    /// Dry, sunny interior — the Midlands and northern farmland.
    Midlands,
    /// Mild and sunny with low rainfall — the east coast.
    EastCoast,
    /// Mild, moderate rainfall — the Derwent, Huon and Bruny in the south.
    South,
    /// Breezy, mild and maritime — King & Flinders out in Bass Strait.
    BassStrait,
}

impl Region {
    pub fn name(self) -> &'static str {
        match self {
            Region::WestCoast => "West Coast",
            Region::Highlands => "Central Highlands",
            Region::Midlands => "Midlands",
            Region::EastCoast => "East Coast",
            Region::South => "South",
            Region::BassStrait => "Bass Strait",
        }
    }

    /// This region's steady climate character, layered on the seasonal baseline
    /// by [`crate::sim::Weather`].
    pub fn climate(self) -> Climate {
        match self {
            // Cool and very wet; rarely clear.
            Region::WestCoast => Climate {
                temp_delta: -1.5,
                wet: 2.4,
                wind: 1.4,
                snow: 1.2,
                sun: 0.6,
            },
            // Cold uplands: frequent snow, below-average warmth.
            Region::Highlands => Climate {
                temp_delta: -4.5,
                wet: 1.5,
                wind: 1.3,
                snow: 3.0,
                sun: 0.8,
            },
            // Dry, sunny interior.
            Region::Midlands => Climate {
                temp_delta: 1.0,
                wet: 0.6,
                wind: 0.9,
                snow: 0.7,
                sun: 1.4,
            },
            // Mild and sunny, the driest coast.
            Region::EastCoast => Climate {
                temp_delta: 1.5,
                wet: 0.55,
                wind: 1.0,
                snow: 0.4,
                sun: 1.5,
            },
            // Temperate and changeable.
            Region::South => Climate {
                temp_delta: 0.0,
                wet: 1.1,
                wind: 1.0,
                snow: 0.8,
                sun: 1.0,
            },
            // Maritime: breezy and mild, seldom frosty or snowy.
            Region::BassStrait => Climate {
                temp_delta: 0.5,
                wet: 1.2,
                wind: 2.0,
                snow: 0.3,
                sun: 1.0,
            },
        }
    }
}

/// Which climate region a map tile belongs to, from its geographic position.
/// Stylised lon/lat bands (with the Bass Strait islands split off to the north).
pub fn region_of(x: i32, y: i32) -> Region {
    let (lon, lat) = lonlat_of_tile(x, y);
    // King & Flinders sit north of the main island's coast.
    if lat > -40.4 {
        return Region::BassStrait;
    }
    // Cold central plateau: a lon/lat box over the highlands.
    if (145.4..=146.8).contains(&lon) && (-42.4..=-41.4).contains(&lat) {
        return Region::Highlands;
    }
    if lon < 145.6 {
        return Region::WestCoast;
    }
    if lat < -42.6 {
        return Region::South;
    }
    if lon > 147.8 {
        return Region::EastCoast;
    }
    Region::Midlands
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::world::{Terrain, World};
    use rand::{SeedableRng, rngs::StdRng};

    #[test]
    fn hex_footprints_cover_every_mask_cell() {
        // The invariant the water mask leans on: neighbouring hexes' footprints
        // meet without a gap, so no baked cell — no stretch of river — can fall
        // between two hexes and vanish. Checked at the shipped mask size and at
        // sizes either side of it, since the masks are deliberately free to be
        // baked finer than the grid.
        for &(cols, rows) in &[
            (MASK_COLS, MASK_ROWS),
            (MASK_COLS * 2, MASK_ROWS * 2),
            (1000, 800),
        ] {
            let (px, py) = (cols as f32 / WORLD_W, rows as f32 / WORLD_H);
            for y in [0, 1, 137, TAS_ROWS / 2] {
                let mut prev: Option<(i32, i32)> = None;
                for x in 0..64 {
                    let (x0, _, x1, _) = footprint(hex::center(x, y), px, py, cols, rows);
                    assert!(x1 >= x0, "empty footprint at ({x}, {y})");
                    if let Some((_, px1)) = prev {
                        assert!(
                            x0 <= px1 + 1,
                            "mask columns {}..{} fall between hexes {} and {} at {cols}x{rows}",
                            px1 + 1,
                            x0 - 1,
                            x - 1,
                            x
                        );
                    }
                    prev = Some((x0, x1));
                }
            }
        }
    }

    #[test]
    fn a_finer_mask_needs_footprint_sampling_to_keep_its_rivers() {
        // Why `Sample::Any` exists. The masks are baked as sharp as the source
        // vectors allow and the grid is sized by `TAS_SCALE`; nothing keeps the
        // two in step. Where the mask is the finer, a hex's centre lands in only
        // some of the cells it covers, so a river stroked one cell wide is
        // sampled full of holes — which is what `Sample::Any` is for.
        let (px, _) = (MASK_COLS as f32 / WORLD_W, MASK_ROWS as f32 / WORLD_H);
        assert!(
            px > 1.05,
            "the shipped mask is no longer finer than the grid ({px} cells per hex); \
             if that is deliberate, `Sample::Any` costs nothing, but this test \
             should be revisited"
        );
        // Consecutive hex centres skip at least one mask column somewhere along
        // the row: those are the cells centre-sampling never sees.
        let centres: Vec<i32> = (0..64).map(|x| (hex::center(x, 0).x * px) as i32).collect();
        let skipped = centres.windows(2).filter(|w| w[1] - w[0] > 1).count();
        assert!(skipped > 0, "no mask column is skipped, so nothing to fix");
    }

    #[test]
    fn mask_loads_with_matching_header_and_plausible_land() {
        let mask = land_mask();
        assert_eq!(mask.len(), (TAS_COLS * TAS_ROWS) as usize);
        let land = mask.iter().filter(|&&l| l).count();
        // Tasmania fills a decent chunk of the framed grid, but is far from the
        // whole thing (Bass Strait, Southern Ocean).
        assert!(land > 30_000, "too little land: {land}");
        assert!(
            land < (TAS_COLS * TAS_ROWS) as usize / 2,
            "too much land: {land}"
        );
    }

    #[test]
    fn baked_masks_inflate_to_their_declared_grids() {
        for (compressed, magic) in [(MASK_ZLIB, b"TASM"), (WATER_ZLIB, b"TASW")] {
            let raw = inflate(compressed);
            assert_eq!(&raw[0..4], magic, "wrong magic");
            let cols = u16::from_le_bytes([raw[4], raw[5]]) as i32;
            let rows = u16::from_le_bytes([raw[6], raw[7]]) as i32;
            assert_eq!((cols, rows), (MASK_COLS, MASK_ROWS), "grid size drifted");
            let bits = (cols * rows) as usize;
            assert_eq!(raw.len(), 8 + bits.div_ceil(8), "truncated or padded mask");
            // Shipping them compressed is the point: both stay well under the
            // raw 1.5 MB each.
            assert!(compressed.len() < raw.len() / 5, "mask barely compressed");
        }
    }

    #[test]
    fn water_mask_carries_rivers_on_land() {
        let water = water_mask();
        let land = land_mask();
        assert_eq!(water.len(), (TAS_COLS * TAS_ROWS) as usize);
        // The rivers + lakes layer (incl. the hand-added Central Plateau lakes)
        // is still a slim tracery, far smaller than the land. Measured as a
        // share of the grid so the bounds hold at any [`TAS_SCALE`].
        //
        // The ceiling is generous because the layer is now OpenStreetMap's full
        // drainage network — every creek and tarn — rather than Natural Earth's
        // handful of trunk rivers: the baked hexes are ~170 m, so a creek only
        // metres wide still costs a whole tile, and Tasmania has a great many
        // creeks. That over-draws the water on purpose. The alternative, seen
        // when only the trunk rivers were baked, was whole districts sitting
        // further from a drink than a colony can fly.
        let wet = water.iter().filter(|&&w| w).count();
        let share = wet as f64 / water.len() as f64;
        assert!(
            share > 0.0005,
            "too little inland water: {wet} ({share:.4})"
        );
        assert!(
            share < 0.09,
            "inland water swamped the map: {wet} ({share:.4})"
        );
        // The Derwent runs inland from Hobart; this lower-estuary tile is baked
        // as fresh water sitting on the island (not open sea).
        let (dx, dy) = tile_of_lonlat(147.08, -42.79); // lower Derwent
        // Search a fixed *ground* distance, so the tolerance doesn't shrink as
        // [`TAS_SCALE`] divides the same country into finer hexes.
        let near = 3 * TAS_SCALE;
        let near_water = (-near..=near).any(|oy| {
            (-near..=near).any(|ox| {
                let (x, y) = (dx + ox, dy + oy);
                (0..TAS_COLS).contains(&x)
                    && (0..TAS_ROWS).contains(&y)
                    && water[(y * TAS_COLS + x) as usize]
            })
        });
        assert!(near_water, "Derwent not found in the water mask");
        assert!(
            land[(dy * TAS_COLS + dx) as usize],
            "river tile should be on land"
        );
    }

    #[test]
    fn lonlat_maps_bbox_corners_to_grid_corners() {
        assert_eq!(tile_of_lonlat(TAS_W, TAS_N), (0, 0));
        assert_eq!(tile_of_lonlat(TAS_E, TAS_S), (TAS_COLS - 1, TAS_ROWS - 1));
        // Spreyton (starter locality) sits on land.
        let mask = land_mask();
        let (sx, sy) = tile_of_lonlat(146.32, -41.25);
        assert!(
            mask[(sy * TAS_COLS + sx) as usize],
            "Spreyton should be on land"
        );
    }

    #[test]
    fn tasmania_world_seats_the_hive_on_land_in_a_real_sea() {
        let mut rng = StdRng::seed_from_u64(7);
        let world = World::tasmania(7, &mut rng);
        assert_eq!((world.w, world.h), (TAS_COLS, TAS_ROWS));
        // The starter hive must not be dropped into the ocean.
        let home = world.get(world.hive_pos.0, world.hive_pos.1).unwrap();
        assert_ne!(home.terrain, Terrain::Water, "hive placed in the sea");
        // The island genuinely sits in water and carries forage.
        assert!(
            world.tiles.iter().any(|t| t.terrain == Terrain::Water),
            "no sea"
        );
        assert!(
            world.tiles.iter().any(|t| t.terrain != Terrain::Water),
            "no land"
        );
        assert!(world.tiles.iter().any(|t| t.flowers.is_some()), "no forage");
        // Rivers/lakes are stamped as water *inland*: find a water tile whose
        // four neighbours are all dry land (open sea never is), proving the
        // baked waterways survived into terrain.
        let interior_water = (1..world.h - 1).any(|y| {
            (1..world.w - 1).any(|x| {
                world.get(x, y).unwrap().terrain == Terrain::Water
                    && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|(dx, dy)| {
                        world.get(x + dx, y + dy).unwrap().terrain != Terrain::Water
                    })
            })
        });
        assert!(interior_water, "no inland river/lake water in the terrain");
    }

    #[test]
    fn regions_match_known_localities() {
        let reg = |lon, lat| {
            let (x, y) = tile_of_lonlat(lon, lat);
            region_of(x, y)
        };
        assert_eq!(reg(145.33, -42.15), Region::WestCoast, "Strahan");
        assert_eq!(reg(148.24, -41.32), Region::EastCoast, "St Helens");
        assert_eq!(reg(146.7, -41.9), Region::Highlands, "Great Lake");
        assert_eq!(reg(147.33, -42.88), Region::South, "Hobart");
        assert_eq!(reg(143.98, -39.88), Region::BassStrait, "King Island");
        assert_eq!(reg(148.05, -40.0), Region::BassStrait, "Flinders Island");
    }

    #[test]
    fn the_map_is_laid_out_at_tasmanias_real_proportions() {
        // The baked constant must agree with the mid-latitude cosine it stands
        // in for (const fns can't call `cos`).
        let mid = (TAS_N + TAS_S) / 2.0;
        let km_per_deg_lon = 111.320 * (mid.to_radians()).cos().abs();
        assert!(
            (km_per_deg_lon - KM_PER_DEG_LON).abs() < 0.05,
            "{km_per_deg_lon}"
        );

        // Tasmania is about 400 km across and 470 km tall: taller than wide.
        // World space must carry that shape, since hexes are regular.
        let ground = MAP_W_KM / MAP_H_KM;
        let world = WORLD_W / WORLD_H;
        assert!(
            (world - ground).abs() < 1e-4,
            "world {world} vs ground {ground}"
        );
        assert!(world < 1.0, "the island should be taller than it is wide");

        // And the land itself, as sampled onto hexes, has that shape too.
        let land = land_mask();
        let (mut x0, mut x1, mut y0, mut y1) = (TAS_COLS, 0, TAS_ROWS, 0);
        for y in 0..TAS_ROWS {
            for x in 0..TAS_COLS {
                if land[(y * TAS_COLS + x) as usize] {
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                    y0 = y0.min(y);
                    y1 = y1.max(y);
                }
            }
        }
        let w = (x1 - x0) as f32 * hex::COL_STEP;
        let h = (y1 - y0) as f32;
        assert!(w < h, "land bbox {w} x {h} — the island came out too wide");
    }

    #[test]
    fn regional_climate_has_the_expected_character() {
        // The west coast is far wetter than the dry Midlands.
        assert!(Region::WestCoast.climate().wet > Region::Midlands.climate().wet);
        // The highlands run cold; the east coast runs warm.
        assert!(Region::Highlands.climate().temp_delta < 0.0);
        assert!(Region::EastCoast.climate().temp_delta > 0.0);
        // The east coast is sunnier than the cloudy west.
        assert!(Region::EastCoast.climate().sun > Region::WestCoast.climate().sun);
    }
}
