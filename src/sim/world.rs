use noise::{Fbm, NoiseFn, Perlin};
use rand::{Rng, RngExt};
use serde::{Deserialize, Serialize};

use super::time::{Clock, Season};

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
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct FlowerPatch {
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
}

impl FlowerPatch {
    pub fn has_nectar(&self) -> bool {
        self.nectar >= 1.0
    }
    pub fn has_pollen(&self) -> bool {
        self.pollen >= 1.0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tile {
    pub terrain: Terrain,
    pub elevation: f32,
    pub explored: bool,
    pub flowers: Option<FlowerPatch>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct World {
    pub w: i32,
    pub h: i32,
    pub tiles: Vec<Tile>,
    pub hive_pos: (i32, i32),
}

const FLOWER_PALETTE: [(u8, u8, u8); 6] = [
    (235, 64, 52),   // red
    (240, 150, 40),  // orange
    (240, 220, 90),  // yellow
    (230, 120, 200), // pink
    (170, 110, 230), // purple
    (245, 245, 245), // white
];

/// Roughly this share of flower patches are pollen-heavy, nectar-poor "wattle"
/// type sources (think of wattle/acacia, which yields abundant pollen but
/// almost no nectar). The rest are nectar-forward. Keeping wattles a minority
/// makes nectar the landscape's staple and pollen the scarcer resource, as in a
/// real one.
const WATTLE_FRACTION: f32 = 0.18;
/// Global scale on every patch's pollen capacity. Flowers offer far more nectar
/// than pollen, so pollen is the tighter forage bottleneck (matching how a
/// colony is usually nectar-rich but has to work for its protein).
const POLLEN_YIELD_SCALE: f32 = 0.6;
/// Fraction of a patch's capacity restored each regeneration step (every 25
/// ticks), scaled by season and daylight. Making regrowth proportional to
/// capacity means a rich nectar field replenishes far more nectar per step than
/// a thin pollen source does pollen.
const REGEN_FRAC: f32 = 0.03;

impl World {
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

    /// Nearest water tile to `from` (used to route the hive's water crew). Scans
    /// the whole map once; water sources are static so callers cache the result.
    pub fn nearest_water(&self, from: (i32, i32)) -> Option<(i32, i32)> {
        let mut best: Option<((i32, i32), i64)> = None;
        for y in 0..self.h {
            for x in 0..self.w {
                if self.get(x, y).map(|t| t.terrain == Terrain::Water).unwrap_or(false) {
                    let dx = (x - from.0) as i64;
                    let dy = (y - from.1) as i64;
                    let d = dx * dx + dy * dy;
                    if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                        best = Some(((x, y), d));
                    }
                }
            }
        }
        best.map(|(p, _)| p)
    }

    pub fn get_mut(&mut self, x: i32, y: i32) -> Option<&mut Tile> {
        self.idx(x, y).map(move |i| &mut self.tiles[i])
    }

    /// Reveal a tile. Returns Some((x,y)) if this call *newly* explored a tile
    /// that carries flowers, so the caller can register it as a known forage
    /// source.
    pub fn reveal(&mut self, x: i32, y: i32) -> Option<(i32, i32)> {
        if let Some(i) = self.idx(x, y) {
            let tile = &mut self.tiles[i];
            if !tile.explored {
                tile.explored = true;
                if tile.flowers.is_some() {
                    return Some((x, y));
                }
            }
        }
        None
    }

    /// Regenerate flower resources. Called every tick but only does real work on
    /// a coarse schedule to stay cheap on large worlds.
    pub fn regenerate(&mut self, clock: &Clock) {
        if clock.tick % 25 != 0 {
            return;
        }
        let factor = (0.3 + 0.7 * clock.light()) * clock.season().flower_factor();
        let regen_frac = REGEN_FRAC * factor;
        for tile in &mut self.tiles {
            if let Some(f) = &mut tile.flowers {
                f.nectar = (f.nectar + f.max_nectar * regen_frac).min(f.max_nectar);
                f.pollen = (f.pollen + f.max_pollen * regen_frac).min(f.max_pollen);
            }
        }
    }

    pub fn generate(w: i32, h: i32, seed: u32, rng: &mut impl Rng) -> World {
        Self::build(w, h, seed, rng, None, (w / 2, h / 2))
    }

    /// Build the real map of Tasmania: the baked land mask decides sea vs land,
    /// and the usual elevation/moisture/bloom noise dresses the land tiles with
    /// terrain and blossom. Ocean tiles are always [`Terrain::Water`], so the
    /// island sits in a real sea the coastal foragers can draw water from. The
    /// starter colony is seeded in the apple country around Spreyton on the
    /// north coast (design §11.3).
    pub fn tasmania(seed: u32, rng: &mut impl Rng) -> World {
        use super::tasmania::{land_mask, tile_of_lonlat, TAS_COLS, TAS_ROWS};
        let land = land_mask();
        let start = tile_of_lonlat(146.32, -41.25); // Spreyton
        Self::build(TAS_COLS, TAS_ROWS, seed, rng, Some(&land), start)
    }

    /// Shared world builder. With `land = None` the whole grid is terrain
    /// (procedural island: low elevation carves lakes/rivers). With a land mask
    /// supplied, off-mask tiles are forced to open water and on-mask tiles are
    /// always dry land, giving the baked Tasmania coastline. `start` is the tile
    /// the hive-placement search fans out from.
    fn build(
        w: i32,
        h: i32,
        seed: u32,
        rng: &mut impl Rng,
        land: Option<&[bool]>,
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

        for y in 0..h {
            for x in 0..w {
                let is_land = land.map(|m| m[(y * w + x) as usize]);
                let e_raw = elev_fbm.get([x as f64 * escale, y as f64 * escale]);
                let m_raw = moist_fbm.get([x as f64 * mscale, y as f64 * mscale]);
                let b_raw = bloom_fbm.get([x as f64 * bscale, y as f64 * bscale]);
                // Map noise from ~[-1,1] to [0,1].
                let e = ((e_raw + 1.0) * 0.5).clamp(0.0, 1.0) as f32;
                let m = ((m_raw + 1.0) * 0.5).clamp(0.0, 1.0) as f32;
                let bloom = ((b_raw + 1.0) * 0.5).clamp(0.0, 1.0) as f32;

                let terrain = match is_land {
                    // Off the Tasmania mask: open sea.
                    Some(false) => Terrain::Water,
                    // On the mask (or procedural, where low ground floods).
                    _ => {
                        if is_land.is_none() && e < 0.30 {
                            Terrain::Water
                        } else if e > 0.80 {
                            Terrain::Hill
                        } else if m > 0.62 {
                            Terrain::Forest
                        } else if m > 0.42 {
                            Terrain::Meadow
                        } else {
                            Terrain::Grass
                        }
                    }
                };

                // Flower density is driven by how strongly this spot is in a
                // bloom field; below the threshold the ground is bare.
                let flowers = match terrain {
                    Terrain::Meadow if bloom > 0.50 => {
                        let strength = ((bloom - 0.50) / 0.50).clamp(0.0, 1.0);
                        Some(make_patch(rng, 0.25 + 0.25 * strength, 0.4 + 0.5 * strength))
                    }
                    Terrain::Forest if bloom > 0.58 && rng.random::<f32>() < 0.6 => {
                        Some(make_patch(rng, 0.1, 0.4))
                    }
                    _ => None,
                };

                tiles.push(Tile { terrain, elevation: e, explored: false, flowers });
            }
        }

        let mut world = World { w, h, tiles, hive_pos: (w / 2, h / 2) };
        world.place_hive(start);
        world
    }

    /// Find a pleasant spot near `center` for the hive and clear the fog
    /// around it so the player starts with a small known area. The spot is
    /// chosen to have at least some flowering fields within foraging reach so a
    /// fresh colony isn't stranded in a barren stretch.
    fn place_hive(&mut self, center: (i32, i32)) {
        let (cx, cy) = center;
        let flowers_within = |world: &World, x: i32, y: i32, r: i32| -> usize {
            let mut n = 0;
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx * dx + dy * dy <= r * r
                        && world.get(x + dx, y + dy).map(|t| t.flowers.is_some()).unwrap_or(false)
                    {
                        n += 1;
                    }
                }
            }
            n
        };

        let mut best = (cx, cy);
        let mut secondary: Option<(i32, i32)> = None;
        let mut fallback: Option<(i32, i32)> = None;
        'search: for r in 0..(self.w.max(self.h)) {
            for dy in -r..=r {
                for dx in -r..=r {
                    let (x, y) = (cx + dx, cy + dy);
                    if let Some(t) = self.get(x, y) {
                        if matches!(t.terrain, Terrain::Grass | Terrain::Meadow) {
                            if fallback.is_none() {
                                fallback = Some((x, y));
                            }
                            // Prefer a home with forage in range...
                            if flowers_within(self, x, y, 30) >= 12 {
                                // ...but not right on the doorstep: a barren
                                // buffer around the hive means bees must fly out
                                // to reach the blossom fields.
                                if flowers_within(self, x, y, 9) == 0 {
                                    best = (x, y);
                                    break 'search;
                                }
                                if secondary.is_none() {
                                    secondary = Some((x, y));
                                }
                            }
                        }
                    }
                }
            }
        }
        if best == (cx, cy) {
            best = secondary.or(fallback).unwrap_or(best);
        }
        self.hive_pos = best;
        // Reveal a starting radius around the hive.
        for dy in -5..=5 {
            for dx in -5..=5 {
                if dx * dx + dy * dy <= 25 {
                    self.reveal(best.0 + dx, best.1 + dy);
                }
            }
        }
    }
}

fn make_patch(rng: &mut impl Rng, min_d: f32, max_d: f32) -> FlowerPatch {
    let density = rng.random_range(min_d..max_d);
    // Overall floral yield of the patch, before the nectar/pollen split.
    let cap = 20.0 + density * 60.0;
    // Most patches are nectar-forward; a minority are pollen-heavy, nectar-poor
    // wattle-type sources. This makes nectar the staple and pollen the scarcer
    // forage across the map.
    let wattle = rng.random::<f32>() < WATTLE_FRACTION;
    let (nectar_yield, pollen_yield) = if wattle {
        (rng.random_range(0.03..0.15), rng.random_range(0.55..1.0))
    } else {
        (rng.random_range(0.70..1.0), rng.random_range(0.08..0.30))
    };
    let max_nectar = cap * nectar_yield;
    let max_pollen = cap * pollen_yield * POLLEN_YIELD_SCALE;
    // Displayed "share of the blossom oriented to pollen", derived from the
    // actual capacities so the tile panel's N/P figures stay truthful.
    let pollen_ratio = max_pollen / (max_nectar + max_pollen).max(1e-3);
    let color = FLOWER_PALETTE[rng.random_range(0..FLOWER_PALETTE.len())];
    FlowerPatch {
        density,
        pollen_ratio,
        nectar: max_nectar * rng.random_range(0.4..1.0),
        max_nectar,
        pollen: max_pollen * rng.random_range(0.4..1.0),
        max_pollen,
        color,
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
