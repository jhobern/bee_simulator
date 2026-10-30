//! The baked Tasmania land + water masks.
//!
//! `tasmania_mask.bin.zlib` (land/ocean) and `tasmania_water.bin.zlib` (inland
//! rivers + lakes) are generated offline by `tools/bake_tasmania.py`. The
//! coastline is assembled from OpenStreetMap's `natural=coastline` ways
//! (© OpenStreetMap contributors, ODbL — `tools/fetch_tas_coastline.py`),
//! which replaced `ne_10m_land` because Natural Earth's 1:10m generalisation
//! ends the Derwent estuary at -42.780, 5.6 km short of the Bridgewater
//! causeway. The waterways are still Natural Earth's public-domain vectors —
//! `ne_10m_rivers_lake_centerlines`, `ne_10m_rivers_australia` and
//! `ne_10m_lakes` (see the design doc §11.5). The Central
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
use super::time::{Climate, MonthNormals, YearNormals};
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
/// The ground one hex covers, in kilometres (≈0.173 km).
pub const KM_PER_HEX: f32 = MAP_H_KM / WORLD_H;

static MASK_ZLIB: &[u8] = include_bytes!("tasmania_mask.bin.zlib");
static WATER_ZLIB: &[u8] = include_bytes!("tasmania_water.bin.zlib");
static CREEK_ZLIB: &[u8] = include_bytes!("tasmania_creek.bin.zlib");
static VEG_ZLIB: &[u8] = include_bytes!("tasmania_veg.bin.zlib");
static URBAN_ZLIB: &[u8] = include_bytes!("tasmania_urban.bin.zlib");
static ELEV_ZLIB: &[u8] = include_bytes!("tasmania_elev.bin.zlib");

/// Native columns/rows of the baked landcover grids — vegetation and urban,
/// both from TASVEG 5.0 at half the mask's resolution on each axis
/// (0.35 × 0.70 km cells). See `tools/bake_landscape.py` for why that is the
/// resolution: it is still two to four hexes per cell, so a colony's flight
/// radius sees a mosaic rather than one flat class.
const VEG_COLS: i32 = 2296;
const VEG_ROWS: i32 = 1360;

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

/// Unpack a bit-packed mask asset (shared `MAGIC` + `u16 cols` + `u16 rows`
/// header, then row-major bits, MSB first) and resample it onto the hex grid
/// by reading the one cell each hex's centre falls in.
///
/// It did not always read just the centre. The masks are baked finer than the
/// grid, so centre-sampling steps *over* cells — at the shipped sizes it visits
/// every other mask column — and a river stroked one cell wide came out as a
/// dotted line of puddles. The fix was to read a hex's whole [`footprint`] and
/// take the union, which kept the rivers and cost 95 ms of a 305 ms world-gen
/// to produce a map with 13.2% of the island under water against a real 2.3%.
/// Both halves of that are now dealt with in the bake instead: the water mask
/// carries lakes only, where there is nothing thin to lose, and the creeks it
/// used to carry are a separate layer dilated offline (see [`creek_mask`]).
///
/// The mask is stretched over the map's world extent so its non-square cells
/// land on the right ground. Because hexes are laid out in world space —
/// columns [`hex::COL_STEP`] apart, odd columns half a row lower — this is what
/// makes the map's geography agree with the picture the player sees: the hex
/// under a stretch of coast really is the baked coast there, stagger and all.
///
/// Returns a row-major `bool` grid of `TAS_COLS * TAS_ROWS` hexes.
fn unpack_mask(bytes: &[u8], magic: &[u8; 4]) -> Vec<bool> {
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
    let (px, py) = (cols as f32 / WORLD_W, rows as f32 / WORLD_H);
    let mut out = vec![false; (TAS_COLS * TAS_ROWS) as usize];
    for y in 0..TAS_ROWS {
        for x in 0..TAS_COLS {
            let c = hex::center(x, y);
            let sx = ((c.x * px) as i32).clamp(0, cols - 1);
            let sy = ((c.y * py) as i32).clamp(0, rows - 1);
            out[(y * TAS_COLS + x) as usize] = native[(sy * cols + sx) as usize];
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
#[cfg(test)]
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
    unpack_mask(&inflate(MASK_ZLIB), b"TASM")
}

/// The baked inland-water mask (lakes and estuaries): a row-major `bool` grid
/// of `TAS_COLS * TAS_ROWS` tiles (`true` = fresh water). These sit *on* land
/// in [`land_mask`] but world-gen paints them as
/// [`super::world::Terrain::Water`] so the Tamar, Derwent and the western lakes
/// read on the map.
///
/// Centre-sampled, which it could not be while the mask also carried creeks
/// stroked one cell wide. Those now live in [`creek_mask`], dilated in the
/// bake, and with nothing thin left in this layer the footprint scan bought
/// nothing but 77 ms.
pub fn water_mask() -> Vec<bool> {
    unpack_mask(&inflate(WATER_ZLIB), b"TASW")
}

/// The baked creek mask: every waterway OpenStreetMap knows, stroked one cell
/// wide and then dilated two cells either side in the bake.
///
/// A creek is a few metres across and a hex is 170, so a creek can never
/// sensibly *be* a water tile — but a bee drinks from one all the same, which
/// is what [`super::world::Tile::drinkable`] records. Measured on the hex grid
/// this reaches 12.7% of land against the 13.2% the old footprint-sampled
/// water mask covered, so the water crew keeps its reach and the map loses its
/// painted-on rivers.
pub fn creek_mask() -> Vec<bool> {
    unpack_mask(&inflate(CREEK_ZLIB), b"TASC")
}

/// What grows on a tile, as TASVEG 5.0 groups it.
///
/// The discriminants are `VEG_GRP_CODE` from the TASVEG metadata statement,
/// unchanged, so the baked layer *is* this enum and there is no translation
/// table to get wrong. This is deliberately **not** [`super::world::Terrain`]:
/// terrain decides a colour and whether a bee can land, vegetation decides what
/// flowers and how well, and four of the eleven groups draw as one `Forest`
/// while meaning four quite different things to a colony.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum VegClass {
    /// Open sea, and the handful of cells no TASVEG polygon covers. The bake
    /// fills every land cell, so on the real island this is the ocean only.
    Unmapped = 0,
    /// 22.9% of land. The workhorse: *E. globulus*, *E. viminalis*, stringybark
    /// over bursaria and wattle, and S7's spring-to-autumn backbone.
    DryEucalypt = 1,
    /// 16.6%. Tall *E. obliqua*/*regnans*, flowering irregularly 50 m up; the
    /// understorey carries most of what a colony actually gets.
    WetEucalypt = 2,
    /// 11.1%. **Leatherwood** — *Eucryphia lucida* grows here and effectively
    /// nowhere else, and it is the best honey on the island.
    Rainforest = 3,
    /// 2.9%. Blackwood, she-oak, *Banksia marginata*: small, and good out of
    /// season.
    NonEucalypt = 4,
    /// 0.5%. Poor nectar, reliable water.
    Wetland = 5,
    /// 6.4%. *Leptospermum* tea-tree and coastal heath — excellent per hectare.
    Scrub = 6,
    /// 1.9%. Alpine, and 99.9% of it is above 600 m, which is why elevation
    /// never needs to classify terrain itself.
    HighlandTreeless = 7,
    /// 8.7%. **Buttongrass, and a forage desert**: sedges are wind-pollinated.
    /// The most important negative class on the map.
    Moorland = 8,
    /// 1.9%. Modest native forbs.
    NativeGrassland = 9,
    /// 23.9%. Clover pasture, canola, poppies, orchards, and the blackberry and
    /// gorse in the hedgerows — in truth the best forage in Tasmania.
    Modified = 10,
    /// 3.2%. Lakes, rock, scree and sand.
    OtherNatural = 11,
}

impl VegClass {
    /// Every class, so an exhaustive sweep cannot quietly miss one.
    pub const ALL: [VegClass; 11] = [
        VegClass::DryEucalypt,
        VegClass::WetEucalypt,
        VegClass::Rainforest,
        VegClass::NonEucalypt,
        VegClass::Wetland,
        VegClass::Scrub,
        VegClass::HighlandTreeless,
        VegClass::Moorland,
        VegClass::NativeGrassland,
        VegClass::Modified,
        VegClass::OtherNatural,
    ];

    /// Read a baked byte. Anything outside 1..=11 is open sea.
    fn from_code(c: u8) -> VegClass {
        match c {
            1..=11 => VegClass::ALL[c as usize - 1],
            _ => VegClass::Unmapped,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            VegClass::Unmapped => "Unmapped",
            VegClass::DryEucalypt => "Dry eucalypt forest",
            VegClass::WetEucalypt => "Wet eucalypt forest",
            VegClass::Rainforest => "Rainforest",
            VegClass::NonEucalypt => "Non-eucalypt forest",
            VegClass::Wetland => "Saltmarsh and wetland",
            VegClass::Scrub => "Scrub and heathland",
            VegClass::HighlandTreeless => "Highland treeless",
            VegClass::Moorland => "Moorland",
            VegClass::NativeGrassland => "Native grassland",
            VegClass::Modified => "Modified land",
            VegClass::OtherNatural => "Other natural",
        }
    }
}

/// A baked byte-per-cell layer, read at its own resolution.
///
/// World-gen samples these where it stands rather than resampling them onto the
/// hex grid first: pass 1 is already a per-tile parallel walk, so a gather
/// there costs nothing, where a separate full-grid resample cost 17 ms and a
/// 7.26 MB scratch buffer to put the answer in.
pub struct Layer {
    cols: i32,
    rows: i32,
    /// Cells per world unit on each axis.
    px: f32,
    py: f32,
    cells: Vec<u8>,
}

impl Layer {
    fn unpack(bytes: &[u8], magic: &[u8; 4]) -> Layer {
        debug_assert_eq!(&bytes[0..4], magic, "bad Tasmania layer magic");
        let cols = u16::from_le_bytes([bytes[4], bytes[5]]) as i32;
        let rows = u16::from_le_bytes([bytes[6], bytes[7]]) as i32;
        debug_assert_eq!(
            (cols, rows),
            (VEG_COLS, VEG_ROWS),
            "landcover grid size drifted"
        );
        Layer {
            cols,
            rows,
            px: cols as f32 / WORLD_W,
            py: rows as f32 / WORLD_H,
            cells: bytes[8..(8 + (cols * rows) as usize)].to_vec(),
        }
    }

    /// The cell hex `(x, y)`'s centre falls in.
    fn at(&self, x: i32, y: i32) -> u8 {
        let c = hex::center(x, y);
        let sx = ((c.x * self.px) as i32).clamp(0, self.cols - 1);
        let sy = ((c.y * self.py) as i32).clamp(0, self.rows - 1);
        self.cells[(sy * self.cols + sx) as usize]
    }
}

/// The baked TASVEG vegetation layer, at its own resolution.
pub fn veg_layer() -> Layer {
    Layer::unpack(&inflate(VEG_ZLIB), b"TASV")
}

impl Layer {
    /// What grows on hex `(x, y)`.
    pub fn veg_at(&self, x: i32, y: i32) -> VegClass {
        VegClass::from_code(self.at(x, y))
    }

    /// Whether any of hex `(x, y)`'s six neighbours falls in a non-zero cell.
    ///
    /// [`urban_at`] uses it to find the fringe. TASVEG has no "fringe" class —
    /// it maps what is built on, and stops — so the ragged edge where gardens
    /// give out into paddock has to be derived, and one hex out from the
    /// mapped polygons is the narrowest derivation there is.
    ///
    /// Deliberately a hex ring rather than a ring of layer cells. The baked
    /// layer is 2296 x 1360 against the grid's 2670 x 2720, so it is coarser
    /// than the grid in y by a factor of two; dilating in cell space put a
    /// fringe two hex rows deep on every edge: 64,479 fringe hexes around
    /// 26,111 built-up ones, taking urban ground to 3.44% of land against a
    /// built-up 0.99%. Asking in hex space gives 33,832 and 2.28% — still a
    /// large ring, because a ring round many small towns is mostly ring, but
    /// it is now the one-tile skirt the class is meant to describe.
    fn any_near(&self, x: i32, y: i32) -> bool {
        hex::neighbors(x, y)
            .into_iter()
            .any(|(nx, ny)| self.at(nx, ny) != 0)
    }
}

/// The baked TASVEG urban layer, at its own resolution.
///
/// Two codes, both straight from TASVEG 5.0: `FUR` (urban/residential) is 1
/// and `FUM` (urban, built-up) is 2. Together they are 729 km2 — FUM 232 plus
/// FUR 497 — or 1.06% of Tasmania, which is comfortably inside the 0.5-1.5%
/// band S13 assumed when it set the garden weights, so nothing of S13's
/// needed revisiting when this replaced its table.
pub fn urban_layer() -> Layer {
    Layer::unpack(&inflate(URBAN_ZLIB), b"TASU")
}

/// The elevation plane, decoded a band of rows at a time.
///
/// The plane is one byte per hex — 2670 × 2720, 7.26 MB raw — and inflating all
/// of it at once would hold 13% of the finished world's own size in a scratch
/// buffer nobody keeps. The MED predictor each byte is coded against reaches
/// only to the row above, so decoding is row-sequential anyway and handing
/// world-gen one band at a time is the natural shape rather than an imposition.
pub struct ElevPlane {
    zlib: flate2::read::ZlibDecoder<&'static [u8]>,
    cols: usize,
    /// Metres per stored step. 16 m is ±0.05 °C at the lapse rate.
    step: f32,
    /// The row above the next one to decode: the predictor's `up` and `ul`.
    prev: Vec<u8>,
}

impl ElevPlane {
    /// Open the plane and read its header.
    pub fn open() -> ElevPlane {
        use std::io::Read;
        let mut zlib = flate2::read::ZlibDecoder::new(ELEV_ZLIB);
        let mut head = [0u8; 10];
        zlib.read_exact(&mut head)
            .expect("baked Tasmania elevation is not valid zlib");
        debug_assert_eq!(&head[0..4], b"TASE", "bad Tasmania elevation magic");
        let cols = u16::from_le_bytes([head[4], head[5]]) as i32;
        let rows = u16::from_le_bytes([head[6], head[7]]) as i32;
        debug_assert_eq!(
            (cols, rows),
            (TAS_COLS, TAS_ROWS),
            "elevation grid is not the world grid"
        );
        let step = u16::from_le_bytes([head[8], head[9]]) as f32;
        ElevPlane {
            zlib,
            cols: cols as usize,
            step,
            prev: vec![0; cols as usize],
        }
    }

    /// Decode the next `rows` rows, in metres, row-major.
    ///
    /// MED (LOCO-I) prediction: each byte is coded against the median-edge
    /// predictor of its left, upper and upper-left neighbours, which is what
    /// takes the plane from 1,264,563 compressed bytes to 919,853.
    pub fn band(&mut self, rows: i32, out: &mut Vec<f32>) {
        use std::io::Read;
        let cols = self.cols;
        out.clear();
        out.reserve(cols * rows.max(0) as usize);
        let mut res = vec![0u8; cols];
        let mut row = vec![0u8; cols];
        for _ in 0..rows {
            self.zlib
                .read_exact(&mut res)
                .expect("baked Tasmania elevation ended early");
            let (mut left, mut ul) = (0i32, 0i32);
            for x in 0..cols {
                let up = self.prev[x] as i32;
                let (mx, mn) = (left.max(up), left.min(up));
                let med = if ul >= mx {
                    mn
                } else if ul <= mn {
                    mx
                } else {
                    left + up - ul
                };
                let v = (med + res[x] as i32) & 0xFF;
                row[x] = v as u8;
                out.push(v as f32 * self.step);
                ul = up;
                left = v;
            }
            std::mem::swap(&mut self.prev, &mut row);
        }
    }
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

/// A station's twelve months of normals, written in calendar order so the table
/// reads like the Bureau's own page.
///
/// `max` and `min` are the mean daily maximum and minimum temperature in °C;
/// `rain` is the mean number of days in the month with measurable rain
/// (≥ 0.2 mm, except where a table says otherwise).
///
/// **Provenance.** The figures were transcribed from each town's Wikipedia
/// climate box, which reproduces the Bureau of Meteorology's climate statistics
/// for the station named in its caption. They are therefore BoM numbers at one
/// remove, not read off the Bureau's own pages; the station numbers given below
/// are the Bureau's identifiers for those stations and have *not* been
/// independently re-checked against bom.gov.au. Each table records the
/// averaging period its source quotes, which is the 1991–2020 normal for some
/// stations and a longer or later record for others.
const fn year(max: [f32; 12], min: [f32; 12], rain: [f32; 12]) -> YearNormals {
    let mut out = [MonthNormals {
        max: 0.0,
        min: 0.0,
        rain_days: 0.0,
    }; 12];
    let mut i = 0;
    while i < 12 {
        out[i] = MonthNormals {
            max: max[i],
            min: min[i],
            rain_days: rain[i],
        };
        i += 1;
    }
    out
}

pub const HOBART_STATION: &str = "Hobart (Ellerslie Road) 094029";
/// Hobart (Ellerslie Road, Battery Point), station 094029, 1991–2020 normals.
/// 42.89° S, 51 m. January 22.7/13.0 °C, July 12.6/5.2 °C.
pub const HOBART: YearNormals = year(
    [
        22.7, 22.2, 20.7, 17.9, 15.3, 12.7, 12.6, 13.7, 15.7, 17.6, 19.1, 21.0,
    ],
    [
        13.0, 12.8, 11.6, 9.4, 7.6, 5.5, 5.2, 5.6, 6.9, 8.3, 10.0, 11.6,
    ],
    [
        9.5, 9.1, 11.3, 11.1, 12.0, 12.4, 14.1, 15.3, 15.7, 15.0, 13.5, 11.7,
    ],
);

/// Launceston (Ti Tree Bend), station 091237, 1991–2020 normals. 41.42° S, 5 m.
/// The inland north: the hottest summer days in the state and the coldest
/// lowland winter nights, a continental swing the coasts never see.
///
/// The Bureau publishes Ti Tree Bend's rain days on the ≥ 1 mm threshold
/// (87.5 a year) rather than the ≥ 0.2 mm one the other stations here use, so
/// the monthly counts are scaled by Hobart's ratio between the two thresholds
/// (150.7 / 91.0 = 1.656), giving ≈ 145 days a year. That conversion is an
/// estimate, not a published figure.
pub const LAUNCESTON: YearNormals = year(
    [
        24.8, 24.6, 22.7, 18.9, 15.8, 13.3, 12.8, 13.8, 15.7, 18.2, 20.6, 22.7,
    ],
    [
        12.6, 12.5, 10.3, 7.5, 5.0, 2.9, 2.5, 3.5, 5.2, 7.0, 9.1, 10.9,
    ],
    [
        7.9, 7.6, 7.3, 10.8, 12.6, 13.7, 16.2, 18.1, 16.6, 12.6, 11.6, 9.9,
    ],
);

/// Devonport Airport, station 091126, 1991–2020 normals. 41.17° S, 8 m. The
/// north-west coast, where a new game's apiary stands at Spreyton: maritime,
/// with mild summers and the mildest winter minima on the main island.
pub const DEVONPORT: YearNormals = year(
    [
        21.6, 21.8, 20.5, 17.8, 15.4, 13.5, 12.8, 13.1, 14.3, 16.0, 18.0, 19.8,
    ],
    [
        12.4, 12.7, 11.0, 8.8, 6.8, 5.1, 4.7, 4.9, 6.1, 7.4, 9.3, 10.7,
    ],
    [
        7.1, 6.9, 7.8, 9.7, 12.4, 13.0, 15.6, 16.0, 15.1, 12.0, 10.9, 8.8,
    ],
);

/// Swansea, station 092038, 42.12° S, 6 m. The east coast — the *driest* part
/// of Tasmania and the sunniest, but not the hottest: at 22.2 °C its January
/// mean maximum is half a degree *below* Hobart's, because the sea breeze caps
/// the afternoon. The record here is long (1884–2008) rather than the
/// 1991–2020 normal period, so these are slightly cooler than a present-day
/// normal would be.
pub const SWANSEA: YearNormals = year(
    [
        22.2, 22.2, 20.9, 18.6, 15.9, 13.8, 13.3, 14.2, 16.0, 17.7, 19.1, 20.7,
    ],
    [
        11.7, 11.8, 10.4, 8.2, 6.2, 4.4, 3.6, 4.4, 5.8, 7.2, 8.0, 10.6,
    ],
    [
        8.4, 7.3, 9.0, 9.6, 9.6, 10.4, 10.8, 10.8, 11.0, 11.6, 10.3, 10.0,
    ],
);

/// Liawenee, station 096033, on the Central Plateau at 1,057 m. 41.90° S.
/// The coldest place in Australia with a permanent weather station: July
/// 5.7/−1.5 °C, with frost on most winter nights and snow through the cold
/// months. Averaging period 2001–2025 — the station is too young for a
/// 1991–2020 normal.
pub const LIAWENEE: YearNormals = year(
    [
        19.1, 18.2, 16.0, 12.3, 9.0, 6.5, 5.7, 6.7, 9.1, 11.9, 15.0, 16.6,
    ],
    [
        5.6, 5.2, 3.9, 1.9, 0.2, -1.0, -1.5, -1.2, -0.4, 0.8, 2.8, 4.0,
    ],
    [
        9.3, 9.2, 11.8, 13.0, 15.9, 17.3, 19.0, 20.1, 17.4, 16.1, 13.9, 12.7,
    ],
);

/// Strahan Aerodrome, station 097072, 42.16° S, 21 m. The west coast: 1,497 mm
/// of rain on 243 days a year — two days in three — yet mild, because the same
/// westerlies that bring the rain keep the sea air over it. Averaging period
/// 1981–2024.
pub const STRAHAN: YearNormals = year(
    [
        21.1, 21.2, 19.6, 16.8, 14.4, 12.8, 12.3, 13.1, 14.4, 16.3, 18.1, 19.5,
    ],
    [
        11.0, 10.8, 10.0, 8.6, 7.5, 5.7, 5.4, 5.7, 6.4, 7.3, 8.5, 9.8,
    ],
    [
        15.7, 13.3, 18.4, 19.7, 23.3, 22.2, 23.9, 25.2, 23.3, 21.7, 18.1, 18.1,
    ],
);

/// Flinders Island Airport, station 099005, 40.09° S, 10 m. Bass Strait:
/// the warmest nights in the state and the least seasonal swing of any station
/// here, the sea holding both ends of the year in. 1991–2020 normals.
pub const FLINDERS: YearNormals = year(
    [
        22.6, 22.7, 21.4, 18.7, 16.3, 14.3, 13.6, 13.9, 15.3, 17.0, 18.9, 20.7,
    ],
    [
        13.9, 14.1, 12.6, 10.6, 9.0, 7.1, 6.7, 6.8, 7.8, 8.7, 10.5, 12.3,
    ],
    [
        8.1, 7.3, 8.5, 11.6, 14.6, 15.9, 17.0, 17.3, 14.5, 12.3, 10.0, 10.2,
    ],
);

/// Broad climate regions of Tasmania (design §11.2 / §11.4). Boundaries are
/// stylised lon/lat bands rather than real shire lines — enough to give the
/// island distinct local weather without a full climate model — but each one is
/// anchored to a real Bureau of Meteorology station whose normals it uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Region {
    /// Wet, cool, cloudy — the west coast and its rainforest (Strahan,
    /// Queenstown, Zeehan).
    WestCoast,
    /// Cold, snowy uplands of the central plateau.
    Highlands,
    /// Dry, sunny interior — the Midlands and the Tamar.
    Midlands,
    /// Mild and sunny with low rainfall — the east coast.
    EastCoast,
    /// Mild, moderate rainfall — the Derwent, Huon and Bruny in the south.
    South,
    /// Breezy, mild and maritime — King & Flinders out in Bass Strait.
    BassStrait,
    /// The north-west coastal strip — Smithton, Burnie, Devonport and the
    /// apple country around Spreyton. Maritime and much wetter than the
    /// Midlands it used to be lumped in with, with the mildest winters on the
    /// main island.
    NorthWest,
}

impl Region {
    pub const ALL: [Region; 7] = [
        Region::WestCoast,
        Region::NorthWest,
        Region::BassStrait,
        Region::Highlands,
        Region::Midlands,
        Region::EastCoast,
        Region::South,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Region::WestCoast => "West Coast",
            Region::Highlands => "Central Highlands",
            Region::Midlands => "Midlands",
            Region::EastCoast => "East Coast",
            Region::South => "South",
            Region::BassStrait => "Bass Strait",
            Region::NorthWest => "North-West Coast",
        }
    }

    /// This region's climate: the station standing for it, and the character of
    /// its dry days. Temperature and rain frequency come wholly from the
    /// station's normals, so there is no regional "offset" to get wrong — the
    /// east coast is drier *and* no warmer than Hobart because Swansea's
    /// numbers say so.
    ///
    /// `sun` is set from each station's mean annual sunshine where the Bureau
    /// publishes it — Launceston 2,589 h, Liawenee 2,453 h, Hobart 2,393 h,
    /// Devonport 2,370 h, Flinders 2,351 h, Swansea 2,267 h — and from the
    /// west coast's reputation (no sunshine record at Strahan) for the rest.
    /// `wind` is a judgement call: Bass Strait is the windiest place in the
    /// state and the sheltered Midlands the calmest.
    pub fn climate(self) -> Climate {
        match self {
            Region::WestCoast => Climate {
                station: "Strahan Aerodrome 097072",
                lat: -42.16,
                normals: &STRAHAN,
                elev_m: 20.7,
                wind: 1.4,
                sun: 0.6,
            },
            Region::Highlands => Climate {
                station: "Liawenee 096033",
                lat: -41.90,
                normals: &LIAWENEE,
                elev_m: 1054.8,
                wind: 1.3,
                sun: 1.1,
            },
            Region::Midlands => Climate {
                station: "Launceston (Ti Tree Bend) 091237",
                lat: -41.42,
                normals: &LAUNCESTON,
                elev_m: 3.0,
                wind: 0.9,
                sun: 1.3,
            },
            Region::EastCoast => Climate {
                station: "Swansea 092038",
                lat: -42.12,
                normals: &SWANSEA,
                elev_m: 9.6,
                wind: 1.0,
                sun: 1.1,
            },
            Region::South => Climate {
                station: HOBART_STATION,
                lat: -42.89,
                normals: &HOBART,
                elev_m: 29.4,
                wind: 1.0,
                sun: 1.0,
            },
            Region::BassStrait => Climate {
                station: "Flinders Island Airport 099005",
                lat: -40.09,
                normals: &FLINDERS,
                elev_m: 8.5,
                wind: 2.0,
                sun: 1.0,
            },
            Region::NorthWest => Climate {
                station: "Devonport Airport 091126",
                lat: -41.17,
                normals: &DEVONPORT,
                elev_m: 6.9,
                wind: 1.1,
                sun: 1.0,
            },
        }
    }
}

/// Which climate region a map tile belongs to, from its geographic position.
/// Stylised lon/lat bands (with the Bass Strait islands split off to the
/// north). The order of the tests matters: the plateau is cut out first, then
/// the north-west coastal strip, and only then the broad east/west split.
pub fn region_of(x: i32, y: i32) -> Region {
    let (lon, lat) = lonlat_of_tile(x, y);
    // King & Flinders sit north of the main island's coast.
    if lat > -40.4 {
        return Region::BassStrait;
    }
    // Cold central plateau: a lon/lat box over the highlands. Its western edge
    // stops short of the Queenstown–Strahan valleys, which are near sea level
    // and belong to the west coast however close to the plateau they look on a
    // flat map.
    if (145.9..=147.0).contains(&lon) && (-42.3..=-41.4).contains(&lat) {
        return Region::Highlands;
    }
    // The north-west coastal strip, from Smithton through Burnie and Devonport
    // to the Spreyton orchards, stopping short of the Tamar.
    if lat > -41.5 && (145.0..147.0).contains(&lon) {
        return Region::NorthWest;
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

/// How built-up a tile is.
///
/// Three steps rather than a flag, because a bee does not experience the
/// middle of Hobart and a Kingston back garden as the same place: the centre
/// is roofs and roads with a few street trees in it, the suburb is the
/// quarter-acre block that makes urban beekeeping worth doing, and the fringe
/// is the ragged edge where gardens give out into paddock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrbanClass {
    Centre,
    Suburb,
    Fringe,
}

impl UrbanClass {
    /// How built-up this is, as a number, so the resolver can hand a tile two
    /// towns claim to the one that says it is more built-up.
    fn rank(self) -> u8 {
        match self {
            UrbanClass::Centre => 2,
            UrbanClass::Suburb => 1,
            UrbanClass::Fringe => 0,
        }
    }
}

/// A town placed on the world grid: its centre and rings in **world space**,
/// where every hex is 1.0 from each of its neighbours.
///
/// The rings are held in world units rather than in grid steps because the hex
/// grid is not square — columns sit [`hex::COL_STEP`] apart (≈150 m) and rows a
/// full unit (≈173 m), so a circle drawn in `(col, row)` offsets is an ellipse
/// on the ground, 13% narrow east–west. `LANDMARKS` accepts that distortion and
/// documents it, which is defensible across a 33 km apple district; it is not
/// across a town two kilometres wide, where it would shave whole suburbs off
/// the eastern shore and leave the same ground on the Derwent's western side.
/// Measuring in world space costs one multiply and makes the footprint a circle
/// on the ground.
#[derive(Clone, Copy, Debug)]
pub struct TownSite {
    pub name: &'static str,
    pub centre: Vec2,
    pub core: f32,
    pub suburb: f32,
    pub fringe: f32,
}

impl TownSite {
    /// Which ring the world-space point `p` falls in, and how far out it is, or
    /// `None` beyond the fringe.
    fn class_at(&self, p: Vec2) -> Option<(UrbanClass, f32)> {
        let (dx, dy) = (p.x - self.centre.x, p.y - self.centre.y);
        // Every tile on the map asks every town this, so reject the far ones on
        // a compare before paying for the distance.
        if dx.abs() > self.fringe || dy.abs() > self.fringe {
            return None;
        }
        let d2 = dx * dx + dy * dy;
        if d2 > self.fringe * self.fringe {
            return None;
        }
        let class = if d2 <= self.core * self.core {
            UrbanClass::Centre
        } else if d2 <= self.suburb * self.suburb {
            UrbanClass::Suburb
        } else {
            UrbanClass::Fringe
        };
        Some((class, d2))
    }
}

/// Radii of a procedural island's towns, in world units — a country town a
/// couple of kilometres across, the size of Deloraine. Smaller than its
/// Tasmanian equivalent because the maps it goes on are: a 60×40 island would
/// be a quarter town otherwise.
const PROC_TOWN: (f32, f32, f32) = (1.5, 3.5, 6.0);

/// Where a procedural island is looked at for somewhere to put a town, in grid
/// tiles, and how far out the search can reach.
///
/// [`urban_at`] is told a tile and a seed and nothing else — not which map it
/// is on, nor how big that map is — so the procedural sites have to live
/// somewhere every procedural island has: its north-west corner, which is also
/// as far as it is possible to get from the centre tile `World::generate`
/// starts the player on. On the Tasmania grid the same corner is open Bass
/// Strait a long way north of King Island, so the table above answers first and
/// nothing is ever built there (a test holds the mask to it).
const PROC_CANDIDATES: &[(i32, i32)] = &[(4, 4), (14, 3), (21, 8), (5, 14), (15, 15)];

/// The box [`PROC_CANDIDATES`] and their fringes fit inside, so a tile outside
/// it can skip the procedural lookup altogether.
const PROC_BLOCK: (i32, i32) = (30, 24);

/// Lowest elevation a procedural town will stand on, in metres. World-gen
/// floods anything under 480 m into lake or river, so this is a town on dry
/// land with a margin, and taking the lowest candidate above it puts the town
/// on the flat the way a real one sits in a valley rather than on a ridge.
const PROC_TOWN_FLOOR: f32 = 544.0;

/// The procedural island's towns for `seed`, placed once and remembered.
///
/// Placing them reads the elevation field, which means building its noise
/// sources; doing that per tile would cost more than the rest of world-gen, and
/// pass 1 asks from several threads at once. Only tiles inside [`PROC_BLOCK`]
/// ever get here, so the lock is taken a few hundred times per world.
fn procedural_towns(seed: u32) -> std::sync::Arc<[TownSite]> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<u32, Arc<[TownSite]>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(found) = cache.lock().expect("town cache").get(&seed) {
        return Arc::clone(found);
    }
    let placed = place_procedural_towns(seed);
    Arc::clone(
        cache
            .lock()
            .expect("town cache")
            .entry(seed)
            .or_insert(placed),
    )
}

/// One or two towns on the procedural island's low ground, chosen from the
/// seed: the candidates are ranked by the seed's own elevation field, the
/// flattest, lowest dry one is built on, and a second joins it if the seed asks
/// for it and it stands clear of the first.
fn place_procedural_towns(seed: u32) -> std::sync::Arc<[TownSite]> {
    let elevation = super::world::elevation_sampler(seed);
    let (core, suburb, fringe) = PROC_TOWN;
    let mut ranked: Vec<(f32, (i32, i32))> = PROC_CANDIDATES
        .iter()
        .map(|&(x, y)| (elevation(x, y), (x, y)))
        .filter(|&(e, _)| e >= PROC_TOWN_FLOOR)
        .collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let wants_two = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 63 == 1;
    let mut sites: Vec<TownSite> = Vec::new();
    for (_, (x, y)) in ranked {
        let centre = hex::center(x, y);
        let clear = sites
            .iter()
            .all(|s: &TownSite| s.centre.dist(centre) >= fringe * 2.0);
        if !clear {
            continue;
        }
        sites.push(TownSite {
            name: "town",
            centre,
            core,
            suburb,
            fringe,
        });
        if sites.len() == if wants_two { 2 } else { 1 } {
            break;
        }
    }
    sites.into()
}

/// Whether `(x, y)` is built-up, and how much.
///
/// **This was the seam S12 replaces, and this is the replacement.** S13 wrote
/// it against a hand-made table of town centres and radii, for the same reason
/// `LANDMARKS` is a table: the places are real and the game is set in a real
/// island. The table drew each town as three concentric discs, which is why
/// the owner reported the cities rendering as grey circles — Hobart is not a
/// 6 km disc, it is a long thin city squeezed between the Derwent and
/// kunanyi, and no radius can say that. TASVEG can: its `FUM` (urban) and
/// `FUR` (urban/residential) polygons are the surveyed built-up extent,
/// 232 km² and 497 km², 729 km² or 1.06% of the state between them.
///
/// `FUM` maps to [`UrbanClass::Centre`] and `FUR` to [`UrbanClass::Suburb`],
/// which is TASVEG's own distinction between built-up ground and the
/// residential ground around it. [`UrbanClass::Fringe`] is not a TASVEG class
/// and is derived as the one-cell ring around the mapped polygons (see
/// [`Layer::any_near`]), which keeps S13's three-way enum intact without
/// inventing a code the data does not have.
///
/// The procedural map has no landcover at all, so it keeps [`TownSite`] and
/// its discs. A disc is the honest answer for an invented island: there is no
/// survey to disagree with it.
pub fn urban_at(seed: u32, x: i32, y: i32) -> Option<UrbanClass> {
    use std::sync::OnceLock;
    static TAS: OnceLock<Layer> = OnceLock::new();
    let layer = TAS.get_or_init(urban_layer);
    let class = match layer.at(x, y) {
        2 => Some(UrbanClass::Centre),
        1 => Some(UrbanClass::Suburb),
        _ if layer.any_near(x, y) => Some(UrbanClass::Fringe),
        _ => None,
    };
    if class.is_none() && x < PROC_BLOCK.0 && y < PROC_BLOCK.1 {
        // Procedural towns are placed in the grid's top-left block, which on
        // the real island is open sea off the north-west corner, so the two
        // schemes cannot collide. Hobart and Kingston are one continuous run
        // of houses down the Channel Highway, which TASVEG simply maps as
        // such; the disc resolver's tie-break between overlapping towns is
        // still needed here because invented towns can overlap.
        let mut best: Option<(UrbanClass, f32)> = None;
        let p = hex::center(x, y);
        for site in procedural_towns(seed).iter() {
            let Some((c, d2)) = site.class_at(p) else {
                continue;
            };
            if best.is_none_or(|(b, bd2)| (c.rank(), -d2) > (b.rank(), -bd2)) {
                best = Some((c, d2));
            }
        }
        return best.map(|(c, _)| c);
    }
    class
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
    fn the_bake_widens_the_creeks_because_centre_sampling_skips_columns() {
        // The masks are baked as sharp as the source vectors allow and the grid
        // is sized by `TAS_SCALE`; nothing keeps the two in step. Where the mask
        // is the finer, a hex's centre lands in only some of the cells it
        // covers, so a line stroked one cell wide is sampled full of holes.
        // World-gen used to answer that by reading each hex's whole footprint,
        // at 95 ms; the creeks are now dilated in the bake instead, which costs
        // nothing at run time and — because zlib likes longer runs — is also
        // the smaller asset.
        let (px, _) = (MASK_COLS as f32 / WORLD_W, MASK_ROWS as f32 / WORLD_H);
        assert!(
            px > 1.05,
            "the shipped mask is no longer finer than the grid ({px} cells per hex); \
             if that is deliberate the bake need not dilate, but this test \
             should be revisited"
        );
        // Consecutive hex centres skip at least one mask column somewhere along
        // the row: those are the cells centre-sampling never sees, and so the
        // width the dilation has to make up.
        let centres: Vec<i32> = (0..64).map(|x| (hex::center(x, 0).x * px) as i32).collect();
        let skipped = centres.windows(2).filter(|w| w[1] - w[0] > 1).count();
        assert!(
            skipped > 0,
            "no mask column is skipped, so nothing to widen"
        );
    }

    #[test]
    fn creeks_reach_as_far_as_the_footprint_scan_used_to() {
        // The old whole-footprint water mask put 13.2% of land hexes within
        // reach of water, nearly all of it creeks painted as lakes. Splitting
        // them out has to keep that reach or the drinking foragers lose it:
        // lakes (centre-sampled) plus dilated creeks measured 14.9%.
        let land = land_mask();
        let water = water_mask();
        let creek = creek_mask();
        let n = land.iter().filter(|&&l| l).count() as f32;
        let wet = land
            .iter()
            .zip(water.iter().zip(creek.iter()))
            .filter(|&(&l, (&w, &c))| l && (w || c))
            .count() as f32;
        let pct = 100.0 * wet / n;
        assert!(
            (13.2..=17.0).contains(&pct),
            "water or creek on {pct:.2}% of land hexes, against 14.9% when \
             measured and 13.2% under the old footprint-sampled water mask"
        );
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
            world.tiles().any(|(_, _, t)| t.terrain == Terrain::Water),
            "no sea"
        );
        assert!(
            world.tiles().any(|(_, _, t)| t.terrain != Terrain::Water),
            "no land"
        );
        assert!(!world.flora_sites.is_empty(), "no forage");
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
        // This used to assert on `wet`, `snow` and `temp_delta` — hand-set
        // multipliers and offsets that no longer exist. The same character now
        // falls out of the stations' own normals, so assert on those instead.
        let annual_rain =
            |r: Region| -> f32 { r.climate().normals.iter().map(|n| n.rain_days).sum() };
        let january = |r: Region| r.climate().normals[0];
        let july = |r: Region| r.climate().normals[6];

        // The west coast is far wetter than the dry Midlands: Strahan sees rain
        // on two days in three, Launceston on two in five.
        assert!(annual_rain(Region::WestCoast) > annual_rain(Region::Midlands) * 1.5);
        // The highlands run cold — Liawenee's July nights are below freezing.
        assert!(july(Region::Highlands).min < 0.0);
        assert!(january(Region::Highlands).mean() < january(Region::South).mean() - 3.0);
        // The east coast is *not* warmer than Hobart in summer, for all that
        // the old model gave it +1.5 °C: Swansea's sea breeze caps the
        // afternoon half a degree below Hobart's.
        assert!(january(Region::EastCoast).max < january(Region::South).max);
        // But it is the driest coast.
        assert!(annual_rain(Region::EastCoast) < annual_rain(Region::South));
        // The east coast is sunnier than the cloudy west.
        assert!(Region::EastCoast.climate().sun > Region::WestCoast.climate().sun);
        // Bass Strait is the mildest: the sea holds both ends of the year in.
        let swing = |r: Region| january(r).mean() - july(r).mean();
        assert!(swing(Region::BassStrait) < swing(Region::Midlands));
        // Every region names a real station.
        for r in [
            Region::WestCoast,
            Region::Highlands,
            Region::Midlands,
            Region::EastCoast,
            Region::South,
            Region::BassStrait,
            Region::NorthWest,
        ] {
            assert!(
                !r.climate().station.is_empty(),
                "{} has no station",
                r.name()
            );
            assert!(
                (-44.0..-39.0).contains(&r.climate().lat),
                "{} is not in Tasmania",
                r.name()
            );
        }
    }

    #[test]
    fn the_west_coast_valleys_and_the_north_west_coast_sit_in_their_own_regions() {
        let reg = |lon, lat| {
            let (x, y) = tile_of_lonlat(lon, lat);
            region_of(x, y)
        };
        // Queenstown (129 m, ~2,400 mm of rain a year) used to fall inside the
        // "Central Highlands" box; it is a west-coast valley town.
        assert_eq!(reg(145.54, -42.08), Region::WestCoast, "Queenstown");
        assert_eq!(reg(145.33, -42.15), Region::WestCoast, "Strahan");
        // The north-west coast used to be lumped in with the dry Midlands.
        assert_eq!(reg(146.33, -41.23), Region::NorthWest, "Spreyton");
        assert_eq!(reg(146.36, -41.18), Region::NorthWest, "Devonport");
        assert_eq!(reg(145.91, -41.05), Region::NorthWest, "Burnie");
        assert_eq!(reg(145.12, -40.84), Region::NorthWest, "Smithton");
        // ...but the Tamar and the Midlands behind it are unchanged.
        assert_eq!(reg(147.14, -41.44), Region::Midlands, "Launceston");
        assert_eq!(reg(147.14, -41.80), Region::Midlands, "Campbell Town-ish");
        // And the plateau still is the plateau.
        assert_eq!(reg(146.67, -41.90), Region::Highlands, "Liawenee");
        // A new game's apiary stands at Spreyton, so it must get the
        // north-west coast's maritime climate.
        let (sx, sy) = tile_of_lonlat(146.32, -41.25);
        assert_eq!(region_of(sx, sy), Region::NorthWest);
        assert_eq!(
            region_of(sx, sy).climate().station,
            "Devonport Airport 091126"
        );
    }
    #[test]
    fn the_towns_stand_where_tasveg_maps_them() {
        // The gazetteer coordinates S13's table was built from, now asked of
        // the surveyed landcover instead. Each must be built-up ground —
        // `Centre` or `Suburb`, i.e. a mapped TASVEG urban polygon and not
        // merely the derived fringe — and still urban a kilometre out.
        //
        // A finding worth recording, because it is not what I expected.
        // TASVEG's `FUM`/`FUR` split is *not* "CBD versus suburb": all three
        // of these city gazetteer points land on `FUR`, so `urban_at` reads
        // `Suburb` at the Hobart GPO. `FUM` is real and present — 35 `Centre`
        // hexes within a kilometre and a half of the GPO, 48 at Launceston,
        // 8 at Devonport, 8,349 island-wide — but it is mapped as patches
        // inside the urban area rather than as a single core, so no single
        // point can be relied on to be `Centre`. That is the data being
        // honest about a city, and the test asserts what the data supports.
        for (name, lon, lat) in [
            ("Hobart", 147.33, -42.88),
            ("Launceston", 147.14, -41.43),
            ("Devonport", 146.35, -41.18),
        ] {
            let (x, y) = tile_of_lonlat(lon, lat);
            assert!(
                matches!(
                    urban_at(7, x, y),
                    Some(UrbanClass::Centre | UrbanClass::Suburb)
                ),
                "{name} reads {:?}",
                urban_at(7, x, y)
            );
            // A kilometre out in each direction is still the town. Columns
            // are only `COL_STEP` apart, so east and west take more of them
            // to cover the same ground than north and south take rows.
            for (dx, dy) in [(7, 0), (-7, 0), (0, 6), (0, -6)] {
                assert!(
                    urban_at(7, x + dx, y + dy).is_some(),
                    "{name} at ({dx}, {dy})"
                );
            }
            let centres = (-12..=12)
                .flat_map(|dy| (-14..=14).map(move |dx| (dx, dy)))
                .filter(|&(dx, dy)| urban_at(7, x + dx, y + dy) == Some(UrbanClass::Centre))
                .count();
            assert!(centres > 0, "{name} has no built-up core anywhere near it");
        }
    }

    #[test]
    fn the_cities_are_not_grey_circles() {
        // The defect this stage exists to fix. S13 drew each town as three
        // concentric discs round a gazetteer point, and the owner reported
        // the cities rendering as grey circles — which is exactly what they
        // were. Hobart is not a disc: it is a long thin city wedged between
        // the Derwent and kunanyi, and no radius can say that.
        //
        // Flood the built-up ground Hobart's GPO stands in and measure the
        // blob. Measured: 2,470 hexes spanning 13.1 km east-west by 20.1 km
        // north-south, filling 23% of its own bounding box. A disc fills
        // 78.5% of its box by definition, so the fill fraction is the thing
        // to assert: at 23% this cannot be a disc however the radii were
        // chosen, and the bar is set at 50% so that it would still catch a
        // disc half-clipped by the coastline.
        let (x, y) = tile_of_lonlat(147.33, -42.88);
        let mut seen = std::collections::HashSet::new();
        let mut stack = vec![(x, y)];
        seen.insert((x, y));
        let (mut x0, mut x1, mut y0, mut y1) = (x, x, y, y);
        while let Some((cx, cy)) = stack.pop() {
            x0 = x0.min(cx);
            x1 = x1.max(cx);
            y0 = y0.min(cy);
            y1 = y1.max(cy);
            for (nx, ny) in hex::neighbors(cx, cy) {
                if seen.contains(&(nx, ny)) {
                    continue;
                }
                if matches!(
                    urban_at(7, nx, ny),
                    Some(UrbanClass::Centre | UrbanClass::Suburb)
                ) {
                    seen.insert((nx, ny));
                    stack.push((nx, ny));
                }
            }
        }
        assert!(seen.len() > 1_000, "Hobart is only {} hexes", seen.len());
        let a = hex::center(x0, y0);
        let b = hex::center(x1, y1);
        let (w, h) = (b.x - a.x, b.y - a.y);
        assert!(h > w * 1.2, "Hobart is {w:.1} by {h:.1}, which is round");
        // One hex covers `hex::COL_STEP` x 1.0 of world area.
        let fill = seen.len() as f32 * hex::COL_STEP / (w * h);
        assert!(
            fill < 0.50,
            "Hobart fills {:.0}% of its bounding box, which is disc-shaped",
            fill * 100.0
        );
    }

    #[test]
    fn tasvegs_urban_ground_is_about_a_hundredth_of_the_island() {
        // S13 assumed 0.5-1.5% of the island was built up and set its garden
        // weights against that band. TASVEG says 1.06% of the state — `FUM`
        // 232 km² plus `FUR` 497 km² — so the band held and none of S13's
        // weights needed revisiting when the table went.
        //
        // Measured here against the game's own land definition rather than
        // against the state's area: 8,349 `Centre` and 17,762 `Suburb` hexes
        // out of 2,633,438 land hexes, which is 0.99%. The derived fringe
        // adds 33,832 more, 1.28%, for 2.28% of land urban in some degree.
        // The fringe is deliberately outside the band being asserted: it is
        // not built-up ground and S13's weights were never about it.
        let mask = land_mask();
        let (mut land, mut built, mut fringe) = (0u32, 0u32, 0u32);
        for y in 0..TAS_ROWS {
            for x in 0..TAS_COLS {
                if !mask[(y * TAS_COLS + x) as usize] {
                    continue;
                }
                land += 1;
                match urban_at(7, x, y) {
                    Some(UrbanClass::Centre | UrbanClass::Suburb) => built += 1,
                    Some(UrbanClass::Fringe) => fringe += 1,
                    None => {}
                }
            }
        }
        let share = 100.0 * built as f32 / land as f32;
        assert!(
            (0.5..1.5).contains(&share),
            "built-up ground is {share:.2}% of land, outside S13's assumed band"
        );
        assert!(
            fringe > built,
            "a one-hex ring round {built} built-up hexes gave only {fringe}"
        );
    }

    #[test]
    fn the_wilderness_is_not_a_town() {
        for (name, lon, lat) in [
            ("Franklin-Gordon", 145.80, -42.40),
            ("Cradle Mountain", 145.95, -41.68),
            ("Southwest NP", 146.30, -43.30),
            ("Central Plateau", 146.67, -41.90),
            ("Midlands pasture", 147.30, -42.00),
        ] {
            let (x, y) = tile_of_lonlat(lon, lat);
            assert_eq!(urban_at(7, x, y), None, "{name}");
        }
    }

    #[test]
    fn the_procedural_island_builds_on_its_own_low_ground() {
        // Towns on the procedural map come from the seed, so two seeds must not
        // put them in the same place, and both must put them somewhere.
        let placed = |seed: u32| {
            let mut tiles: Vec<(i32, i32)> = Vec::new();
            for y in 0..40 {
                for x in 0..60 {
                    if urban_at(seed, x, y).is_some() {
                        tiles.push((x, y));
                    }
                }
            }
            tiles
        };
        let (a, b) = (placed(12), placed(13));
        assert!(!a.is_empty() && !b.is_empty(), "every island gets a town");
        assert_ne!(a, b, "towns must move with the seed");
        // On the flat, not up a hill, and clear of the centre tile the player
        // starts on.
        let elevation = crate::sim::world::elevation_sampler(12);
        for &(x, y) in &a {
            assert!(
                elevation(x, y) < 1280.0,
                "a town on a hilltop at ({x}, {y})"
            );
            assert!(
                hex::center(x, y).dist(hex::center(30, 20)) > 6.0,
                "a town on the player's doorstep at ({x}, {y})"
            );
        }
    }

    #[test]
    fn the_procedural_towns_corner_is_open_sea_on_tasmania() {
        // The procedural island's towns are looked for in the grid's north-west
        // corner, and `urban_at` is not told which map it is answering for. On
        // the Tasmania grid that corner is Bass Strait well north of King
        // Island: no land, so nothing is ever built on it and the real table is
        // the only thing that puts a town on the island.
        let land = land_mask();
        for y in 0..PROC_BLOCK.1 {
            for x in 0..PROC_BLOCK.0 {
                assert!(
                    !land[(y * TAS_COLS + x) as usize],
                    "({x}, {y}) is land on the Tasmania grid"
                );
            }
        }
    }
}
