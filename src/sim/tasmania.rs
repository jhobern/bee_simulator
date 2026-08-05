//! The baked Tasmania land + water masks.
//!
//! `tasmania_mask.bin` (land/ocean) and `tasmania_water.bin` (inland rivers +
//! lakes) are generated offline by `tools/bake_tasmania.py` from Natural Earth's
//! public-domain vectors — `ne_10m_land` for the coastline, plus
//! `ne_10m_rivers_lake_centerlines`, `ne_10m_rivers_australia` and
//! `ne_10m_lakes` for the waterways (see the design doc §11.5). The Central
//! Plateau lake district (Great Lake, Arthurs, St Clair, ...) is missing from
//! Natural Earth 1:10m, so those outlines come from OpenStreetMap
//! (© OpenStreetMap contributors, ODbL — `tools/data/tas_highland_lakes.geojson`,
//! refreshed by `tools/fetch_highland_lakes.sh`). They frame the
//! whole state — the main island plus Bruny in the south and King & Flinders
//! out in Bass Strait — as bit-packed grids. The bytes are `include_bytes!`'d
//! straight into the binary; the grids are turned into real terrain at world-gen
//! time (see [`super::world::World::tasmania`]), so nothing here bloats a save.

use serde::{Deserialize, Serialize};

use super::time::Climate;

/// How many world tiles each baked-mask cell expands into, per axis. The mask
/// is stored at its native `MASK_COLS × MASK_ROWS` resolution and upsampled at
/// load time. It is currently `1` (the baked mask is already at playable
/// resolution, so the coastline and rivers are crisp), but the upsample path is
/// kept so a future, larger island is a one-line bump here plus a re-bake of
/// the masks at a matching native resolution (see `tools/bake_tasmania.py`). A
/// bigger grid keeps a colony's foragers to a smaller, more realistic slice of
/// the island — bees on one coast no longer reach the other.
pub const TAS_SCALE: i32 = 1;

/// Native columns/rows of the baked mask grids. These MUST match the header
/// written into `tasmania_mask.bin` / `tasmania_water.bin`; the loaders assert
/// it at load.
const MASK_COLS: i32 = 2296;
const MASK_ROWS: i32 = 1360;

/// Columns/rows of the playable world grid, after upsampling the baked mask by
/// [`TAS_SCALE`].
pub const TAS_COLS: i32 = MASK_COLS * TAS_SCALE;
pub const TAS_ROWS: i32 = MASK_ROWS * TAS_SCALE;

/// Geographic bounding box the grid spans (degrees). Column 0 is the western
/// edge, row 0 the northern edge. Used to map real lat/lon landmark coordinates
/// onto tiles (regions and named flora in later phases).
pub const TAS_N: f32 = -39.5;
pub const TAS_S: f32 = -43.75;
pub const TAS_W: f32 = 143.7;
pub const TAS_E: f32 = 148.5;

static MASK_BYTES: &[u8] = include_bytes!("tasmania_mask.bin");
static WATER_BYTES: &[u8] = include_bytes!("tasmania_water.bin");

/// Unpack a bit-packed mask asset (shared `MAGIC` + `u16 cols` + `u16 rows`
/// header, then row-major bits, MSB first) and upsample it to the playable
/// world grid by [`TAS_SCALE`]× per axis (nearest-neighbour, so shapes keep
/// their form). Returns a row-major `bool` grid of `TAS_COLS * TAS_ROWS` tiles.
fn unpack_mask(bytes: &[u8], magic: &[u8; 4]) -> Vec<bool> {
    debug_assert_eq!(&bytes[0..4], magic, "bad Tasmania mask magic");
    let cols = u16::from_le_bytes([bytes[4], bytes[5]]) as i32;
    let rows = u16::from_le_bytes([bytes[6], bytes[7]]) as i32;
    debug_assert_eq!((cols, rows), (MASK_COLS, MASK_ROWS), "mask grid size drifted");
    let bits = &bytes[8..];
    let native_len = (cols * rows) as usize;
    let native: Vec<bool> = (0..native_len)
        .map(|i| (bits[i >> 3] >> (7 - (i & 7))) & 1 == 1)
        .collect();
    if TAS_SCALE == 1 {
        return native;
    }
    let mut out = vec![false; (TAS_COLS * TAS_ROWS) as usize];
    for y in 0..TAS_ROWS {
        let sy = y / TAS_SCALE;
        for x in 0..TAS_COLS {
            let sx = x / TAS_SCALE;
            out[(y * TAS_COLS + x) as usize] = native[(sy * MASK_COLS + sx) as usize];
        }
    }
    out
}

/// The baked land mask: a row-major `bool` grid of `TAS_COLS * TAS_ROWS` tiles
/// (`true` = land, `false` = open sea).
pub fn land_mask() -> Vec<bool> {
    unpack_mask(MASK_BYTES, b"TASM")
}

/// The baked inland-water mask (rivers + lakes): a row-major `bool` grid of
/// `TAS_COLS * TAS_ROWS` tiles (`true` = fresh water). These sit *on* land in
/// [`land_mask`] but world-gen paints them as [`super::world::Terrain::Water`]
/// so the Tamar, Derwent and the western lakes read on the map.
pub fn water_mask() -> Vec<bool> {
    unpack_mask(WATER_BYTES, b"TASW")
}

/// Map a geographic coordinate to its tile on the Tasmania grid, clamped to the
/// grid. Landmark localities are specified in lat/lon (design §11.3); this is
/// how they find their home tile.
pub fn tile_of_lonlat(lon: f32, lat: f32) -> (i32, i32) {
    let c = ((lon - TAS_W) / (TAS_E - TAS_W) * TAS_COLS as f32).floor() as i32;
    let r = ((lat - TAS_N) / (TAS_S - TAS_N) * TAS_ROWS as f32).floor() as i32;
    (c.clamp(0, TAS_COLS - 1), r.clamp(0, TAS_ROWS - 1))
}

/// The (lon, lat) at the centre of tile `(x, y)` — the inverse of
/// [`tile_of_lonlat`]. Used to look up which climate region a tile falls in.
pub fn lonlat_of_tile(x: i32, y: i32) -> (f32, f32) {
    let lon = TAS_W + (TAS_E - TAS_W) * (x as f32 + 0.5) / TAS_COLS as f32;
    let lat = TAS_N + (TAS_S - TAS_N) * (y as f32 + 0.5) / TAS_ROWS as f32;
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
            Region::WestCoast => Climate { temp_delta: -1.5, wet: 2.4, wind: 1.4, snow: 1.2, sun: 0.6 },
            // Cold uplands: frequent snow, below-average warmth.
            Region::Highlands => Climate { temp_delta: -4.5, wet: 1.5, wind: 1.3, snow: 3.0, sun: 0.8 },
            // Dry, sunny interior.
            Region::Midlands => Climate { temp_delta: 1.0, wet: 0.6, wind: 0.9, snow: 0.7, sun: 1.4 },
            // Mild and sunny, the driest coast.
            Region::EastCoast => Climate { temp_delta: 1.5, wet: 0.55, wind: 1.0, snow: 0.4, sun: 1.5 },
            // Temperate and changeable.
            Region::South => Climate { temp_delta: 0.0, wet: 1.1, wind: 1.0, snow: 0.8, sun: 1.0 },
            // Maritime: breezy and mild, seldom frosty or snowy.
            Region::BassStrait => Climate { temp_delta: 0.5, wet: 1.2, wind: 2.0, snow: 0.3, sun: 1.0 },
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
    use rand::{rngs::StdRng, SeedableRng};

    #[test]
    fn mask_loads_with_matching_header_and_plausible_land() {
        let mask = land_mask();
        assert_eq!(mask.len(), (TAS_COLS * TAS_ROWS) as usize);
        let land = mask.iter().filter(|&&l| l).count();
        // Tasmania fills a decent chunk of the framed grid, but is far from the
        // whole thing (Bass Strait, Southern Ocean).
        assert!(land > 30_000, "too little land: {land}");
        assert!(land < (TAS_COLS * TAS_ROWS) as usize / 2, "too much land: {land}");
    }

    #[test]
    fn water_mask_carries_rivers_on_land() {
        let water = water_mask();
        let land = land_mask();
        assert_eq!(water.len(), (TAS_COLS * TAS_ROWS) as usize);
        // The rivers + lakes layer (incl. the hand-added Central Plateau lakes)
        // is still a slim tracery, far smaller than the land.
        let wet = water.iter().filter(|&&w| w).count();
        assert!(wet > 300, "too little inland water: {wet}");
        assert!(wet < 40_000, "inland water swamped the map: {wet}");
        // The Derwent runs inland from Hobart; this lower-estuary tile is baked
        // as fresh water sitting on the island (not open sea).
        let (dx, dy) = tile_of_lonlat(147.08, -42.79); // lower Derwent
        let near_water = (-3..=3).any(|oy| {
            (-3..=3).any(|ox| {
                let (x, y) = (dx + ox, dy + oy);
                (0..TAS_COLS).contains(&x)
                    && (0..TAS_ROWS).contains(&y)
                    && water[(y * TAS_COLS + x) as usize]
            })
        });
        assert!(near_water, "Derwent not found in the water mask");
        assert!(land[(dy * TAS_COLS + dx) as usize], "river tile should be on land");
    }

    #[test]
    fn lonlat_maps_bbox_corners_to_grid_corners() {
        assert_eq!(tile_of_lonlat(TAS_W, TAS_N), (0, 0));
        assert_eq!(tile_of_lonlat(TAS_E, TAS_S), (TAS_COLS - 1, TAS_ROWS - 1));
        // Spreyton (starter locality) sits on land.
        let mask = land_mask();
        let (sx, sy) = tile_of_lonlat(146.32, -41.25);
        assert!(mask[(sy * TAS_COLS + sx) as usize], "Spreyton should be on land");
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
        assert!(world.tiles.iter().any(|t| t.terrain == Terrain::Water), "no sea");
        assert!(world.tiles.iter().any(|t| t.terrain != Terrain::Water), "no land");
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
