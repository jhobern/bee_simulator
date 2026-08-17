use noise::{Fbm, NoiseFn, Perlin};
use rand::{rngs::StdRng, Rng, RngExt, SeedableRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::flora::{
    frac, landmark_applies, pick_species_form, procedural_flora, region_flora, seasonal_species,
    Species, LANDMARKS,
};
use super::hex;
use super::tasmania::{region_of, tile_of_lonlat, TAS_SCALE};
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
    /// World-gen seed, kept so the seasonal flora pass can deterministically
    /// re-pick each tile's staggered plant set the same way every year.
    #[serde(default)]
    pub seed: u32,
    /// Whether this is the real Tasmania map (picks region-specific flora)
    /// rather than the procedural island (one island-wide flora menu).
    #[serde(default)]
    pub on_tasmania: bool,
    /// Indices into `tiles` of every flowering site, so the once-a-month
    /// seasonal flora pass revisits just the blooming tiles instead of the
    /// whole (multi-million-tile) grid.
    #[serde(default)]
    pub flora_sites: Vec<u32>,
    /// The calendar month the presented species were last reseated for; the
    /// seasonal swap only runs when this falls behind the clock.
    #[serde(default)]
    pub flora_month: Option<Month>,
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
/// Fraction of a patch's capacity restored each regeneration step (every 25
/// ticks), scaled by season and daylight. Making regrowth proportional to
/// capacity means a rich nectar field replenishes far more nectar per step than
/// a thin pollen source does pollen.
/// How far from a starting hive site drinking water must be, in hexes at
/// `TAS_SCALE == 1` (the caller scales it), which is comfortably inside a
/// summer forager's round trip. Sites farther than this from water are only
/// chosen when the search turns up nothing better anywhere.
const WATER_REACH: i32 = 50;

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
    /// Distance is measured in world space — what a bee actually flies over the
    /// hex grid — rather than in raw storage coordinates.
    pub fn nearest_water(&self, from: (i32, i32)) -> Option<(i32, i32)> {
        let origin = hex::center(from.0, from.1);
        let mut best: Option<((i32, i32), f32)> = None;
        for y in 0..self.h {
            for x in 0..self.w {
                if self.get(x, y).map(|t| t.terrain == Terrain::Water).unwrap_or(false) {
                    let d = origin.dist(hex::center(x, y));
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
    /// a coarse schedule to stay cheap on large worlds. Each patch grows toward
    /// (or, out of season, decays back to) the fraction of its capacity that its
    /// species is currently in bloom, so the forage landscape rises and falls
    /// with the real Tasmanian floral calendar month by month.
    pub fn regenerate(&mut self, clock: &Clock) {
        if !clock.tick.is_multiple_of(25) {
            return;
        }
        let month = clock.month();
        // Once the calendar month rolls over, re-pick which of each flowering
        // tile's staggered plants is on show, so a field can flower with a
        // different blossom each season (and sit bare when none of its plants
        // are in season). This heavier pass touches only flowering tiles and
        // runs a handful of times a year, not every step.
        if self.flora_month != Some(month) {
            self.reseat_seasonal_flora(month);
            self.flora_month = Some(month);
        }
        let daylight = 0.3 + 0.7 * clock.light();
        let step = REGEN_FRAC * daylight;
        for tile in &mut self.tiles {
            if let Some(f) = &mut tile.flowers {
                let bloom = f.species.bloom(month);
                f.nectar = approach(f.nectar, f.max_nectar * bloom, f.max_nectar * step);
                f.pollen = approach(f.pollen, f.max_pollen * bloom, f.max_pollen * step);
            }
        }
    }

    /// Swap each flowering tile to whichever of its staggered plants is most in
    /// bloom in `month`. Landmark localities keep their signature crop all year
    /// (bare off-season); every other tile draws its plant set from its region
    /// menu, restricted to the tile's growth form. The tile's flower *density*
    /// (coverage) is preserved across the swap — only the species, capacities
    /// and colour change — so a rich field stays a rich field year-round.
    fn reseat_seasonal_flora(&mut self, month: Month) {
        if self.flora_sites.is_empty() {
            return;
        }
        let (w, seed, on_tasmania) = (self.w, self.seed, self.on_tasmania);
        // Resolve the landmark footprints once, exactly as world-gen does, so a
        // locality's signature crop is preserved through the seasonal swap.
        let landmarks: Vec<(i32, i32, Species, i32)> = if on_tasmania {
            LANDMARKS
                .iter()
                .map(|&(lon, lat, sp, r)| {
                    let (lx, ly) = tile_of_lonlat(lon, lat);
                    (lx, ly, sp, r * TAS_SCALE)
                })
                .collect()
        } else {
            Vec::new()
        };
        let sites = std::mem::take(&mut self.flora_sites);
        for &i in &sites {
            let idx = i as usize;
            let (x, y) = (i as i32 % w, i as i32 / w);
            let want_tree = matches!(self.tiles[idx].terrain, Terrain::Forest);
            let active = landmarks
                .iter()
                .find(|(lx, ly, _, r)| {
                    let (dx, dy) = (x - lx, y - ly);
                    dx * dx + dy * dy <= r * r
                })
                .filter(|_| landmark_applies(tile_flora_seed(seed, i)))
                .map(|&(_, _, sp, _)| sp)
                .or_else(|| {
                    let menu = if on_tasmania {
                        region_flora(region_of(x, y))
                    } else {
                        procedural_flora()
                    };
                    seasonal_species(menu, tile_flora_seed(seed, i), want_tree, month)
                });
            if let (Some(sp), Some(f)) = (active, self.tiles[idx].flowers.as_mut())
                && f.species != sp
            {
                reseat_patch(f, seed, i, sp, month);
            }
        }
        self.flora_sites = sites;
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
        use super::tasmania::{land_mask, tile_of_lonlat, water_mask, TAS_COLS, TAS_ROWS};
        let land = land_mask();
        let water = water_mask();
        let start = tile_of_lonlat(146.32, -41.25); // Spreyton
        Self::build(TAS_COLS, TAS_ROWS, seed, rng, Some(&land), Some(&water), start)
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

        // On the real Tasmania map, resolve each named locality's signature crop
        // to a tile + radius so world-gen can paint Spreyton with apple blossom,
        // Bridestowe with lavender, and so on. Empty on the procedural island.
        let on_tasmania = land.is_some();
        let landmarks: Vec<(i32, i32, Species, i32)> = if on_tasmania {
            LANDMARKS
                .iter()
                .map(|&(lon, lat, sp, r)| {
                    let (lx, ly) = tile_of_lonlat(lon, lat);
                    // Landmark radii are authored in native-mask tiles; scale
                    // them up so a locality keeps its real-world footprint on
                    // the upsampled world grid.
                    (lx, ly, sp, r * TAS_SCALE)
                })
                .collect()
        } else {
            Vec::new()
        };

        // Pass 1 (parallel, positional): everything that is a pure function of a
        // tile's coordinates — the three FBM noise fields, terrain, and which
        // named-landmark crop (if any) covers the tile. This is the bulk of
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
                let landmark = lms
                    .iter()
                    .find(|(lx, ly, _, r)| {
                        let (dx, dy) = (x - lx, y - ly);
                        dx * dx + dy * dy <= r * r
                    })
                    .map(|&(_, _, sp, _)| sp);
                TilePlan { terrain, elevation: e, bloom, landmark }
            })
            .collect();

        // Pass 2 (sequential): dress each tile with forage, drawing from `rng`.
        // Walking the tiles in order reproduces exactly the RNG draw sequence of
        // the old single loop, so the generated map is byte-for-byte identical
        // (and existing saves/tests keep working) — only the expensive noise
        // work above was parallelised. Water tiles never bloom and draw nothing.
        for (i, plan) in plans.iter().enumerate() {
            let terrain = plan.terrain;
            let flowers = if matches!(terrain, Terrain::Water) {
                None
            } else if let Some(sp) = plan
                .landmark
                .filter(|_| landmark_applies(tile_flora_seed(seed, i as u32)))
            {
                // Signature crop: dense and reliable, and allowed to bloom even
                // on plain grass so the locality reads clearly.
                if rng.random::<f32>() < 0.85 {
                    Some(make_patch(rng, sp, 0.45, 0.9))
                } else {
                    None
                }
            } else {
                let (x, y) = (i as i32 % w, i as i32 / w);
                let menu = if on_tasmania {
                    region_flora(region_of(x, y))
                } else {
                    procedural_flora()
                };
                match terrain {
                    Terrain::Meadow if plan.bloom > 0.50 => {
                        let strength = ((plan.bloom - 0.50) / 0.50).clamp(0.0, 1.0);
                        let sp = pick_species_form(menu, rng.random::<f32>(), false);
                        Some(make_patch(rng, sp, 0.25 + 0.25 * strength, 0.4 + 0.5 * strength))
                    }
                    Terrain::Forest if plan.bloom > 0.58 && rng.random::<f32>() < 0.6 => {
                        let sp = pick_species_form(menu, rng.random::<f32>(), true);
                        Some(make_patch(rng, sp, 0.1, 0.4))
                    }
                    _ => None,
                }
            };
            if flowers.is_some() {
                flora_sites.push(i as u32);
            }
            tiles.push(Tile { terrain, elevation: plan.elevation, explored: false, flowers });
        }

        let mut world = World {
            w,
            h,
            tiles,
            hive_pos: (w / 2, h / 2),
            seed,
            on_tasmania,
            flora_sites,
            flora_month: None,
        };
        world.place_hive(start);
        world
    }

    /// Find a pleasant spot near `center` for the hive and clear the fog
    /// around it so the player starts with a small known area. The spot is
    /// chosen to have at least some flowering fields within foraging reach so a
    /// fresh colony isn't stranded in a barren stretch.
    fn place_hive(&mut self, center: (i32, i32)) {
        let (cx, cy) = center;
        let (w, h) = (self.w, self.h);
        // Row-wise prefix sums of "does this tile have flowers?", so a circular
        // forage count becomes O(radius) (one span per row) instead of O(r^2)
        // per candidate. On the real Tasmania coast the hive search can probe
        // many barren tiles, and this is what dominated world-gen there.
        let stride = (w + 1) as usize;
        let mut psum = vec![0i32; stride * h as usize];
        for y in 0..h {
            let base = y as usize * stride;
            let row = y as usize * w as usize;
            for x in 0..w {
                psum[base + x as usize + 1] =
                    psum[base + x as usize] + self.tiles[row + x as usize].flowers.is_some() as i32;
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
        let bloom_months = |x: i32, y: i32| -> usize {
            let mut per_month = [0.0f32; 12];
            for (tx, ty) in hex::disc(x, y, 16) {
                if let Some(f) = self.get(tx, ty).and_then(|t| t.flowers.as_ref()) {
                    for (m, slot) in per_month.iter_mut().enumerate() {
                        *slot += f.species.bloom(Month::from_index(m as u64)) * f.density;
                    }
                }
            }
            let peak = per_month.iter().copied().fold(0.0f32, f32::max);
            if peak <= 0.0 {
                return 0;
            }
            per_month.iter().filter(|&&v| v >= peak * 0.15).count()
        };

        let mut best: Vec<(i64, i32, i32)> = Vec::new();
        let mut secondary: Vec<(i64, i32, i32)> = Vec::new();
        let mut fallback: Option<(i32, i32)> = None;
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
                    if flowers_within(x, y, 3) == 0 {
                        best.push((score, x, y));
                    } else {
                        secondary.push((score, x, y));
                    }
                }
            }
            if !best.is_empty() || !secondary.is_empty() {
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
                    self.get(tx, ty).map(|t| t.terrain == Terrain::Water).unwrap_or(false)
                })
        };
        // Re-rank only the strongest handful by season coverage, since scanning
        // a species histogram per candidate is far dearer than a flower count.
        // Water beats forage: the richest meadow is no use to a colony that
        // cannot drink, so a site within reach of water outranks every site
        // that isn't, and the flower score only settles the order within each
        // group.
        let pick = |mut v: Vec<(i64, i32, i32)>| -> Option<(i32, i32)> {
            if v.is_empty() {
                return None;
            }
            v.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
            v.truncate(48);
            v.into_iter()
                .max_by_key(|&(s, x, y)| {
                    (water_in_reach(x, y), s * (1 + bloom_months(x, y) as i64))
                })
                .map(|(_, x, y)| (x, y))
        };
        let best = pick(best)
            .or_else(|| pick(secondary))
            .or(fallback)
            .unwrap_or((cx, cy));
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
fn approach(cur: f32, target: f32, rate: f32) -> f32 {
    if cur < target {
        (cur + rate).min(target)
    } else {
        (cur - rate).max(target)
    }
}

/// Positional (RNG-free) result of world-gen's parallel pass 1 for one tile:
/// its terrain, elevation, bloom-field strength and any named-landmark crop.
/// Pass 2 walks these in order to add forage, keeping RNG draws deterministic.
#[derive(Clone, Copy)]
struct TilePlan {
    terrain: Terrain,
    elevation: f32,
    bloom: f32,
    landmark: Option<Species>,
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
fn reseat_patch(f: &mut FlowerPatch, seed: u32, i: u32, species: Species, month: Month) {
    let cap = 20.0 + f.density * 60.0;
    let (nectar_share, pollen_share) = species.yield_shares();
    let mut state = tile_flora_seed(seed, i) ^ (species as u64).wrapping_mul(0x85EBCA6B69B9773D);
    let n_jit = 0.85 + 0.30 * frac(&mut state);
    let p_jit = 0.85 + 0.30 * frac(&mut state);
    let max_nectar = cap * nectar_share * n_jit;
    let max_pollen = cap * pollen_share * p_jit * POLLEN_YIELD_SCALE;
    f.species = species;
    f.max_nectar = max_nectar;
    f.max_pollen = max_pollen;
    f.pollen_ratio = max_pollen / (max_nectar + max_pollen).max(1e-3);
    f.color = species.color();
    // Start the new plant partway into its current bloom so it isn't dead for
    // days after the swap; regenerate() then settles it to its bloom cap.
    let bloom = species.bloom(month);
    f.nectar = max_nectar * bloom * 0.5;
    f.pollen = max_pollen * bloom * 0.5;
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
    use super::*;
    use super::super::tasmania::tile_of_lonlat;
    use crate::sim::time::Clock;
    use rand::{rngs::StdRng, SeedableRng};

    #[test]
    fn spreyton_is_apple_country() {
        let mut rng = StdRng::seed_from_u64(3);
        let world = World::tasmania(3, &mut rng);
        let (sx, sy) = tile_of_lonlat(146.32, -41.25); // Spreyton
        // The landmark seeding should paint the locality with apple blossom.
        let mut apples = 0;
        for dy in -6..=6 {
            for dx in -6..=6 {
                let sp = world.get(sx + dx, sy + dy).and_then(|t| t.flowers.as_ref()).map(|f| f.species);
                if sp == Some(Species::AppleBlossom) {
                    apples += 1;
                }
            }
        }
        assert!(apples > 10, "Spreyton should be dense apple blossom, got {apples}");
    }

    #[test]
    fn bloom_windows_drive_seasonal_forage() {
        // A single apple-blossom patch offers forage in spring and none in the
        // depth of winter, because regeneration tracks the species' bloom curve.
        let make_world = || {
            let mut r = StdRng::seed_from_u64(1);
            let patch = make_patch(&mut r, Species::AppleBlossom, 0.85, 0.86);
            World {
                w: 1,
                h: 1,
                tiles: vec![Tile {
                    terrain: Terrain::Meadow,
                    elevation: 0.5,
                    explored: true,
                    flowers: Some(patch),
                }],
                hive_pos: (0, 0),
                seed: 1,
                on_tasmania: false,
                flora_sites: Vec::new(),
                flora_month: None,
            }
        };
        let mut spring = make_world();
        let mut winter = make_world();

        // Midday in September (day 1) vs midday in deep winter/July (day 40).
        use super::super::time::{Month, TICKS_PER_DAY};
        let spring_clock = Clock { tick: TICKS_PER_DAY + 1000 };
        let winter_clock = Clock { tick: 40 * TICKS_PER_DAY + 1000 };
        assert_eq!(spring_clock.month(), Month::September);
        assert_eq!(winter_clock.month(), Month::July);
        for _ in 0..400 {
            spring.regenerate(&spring_clock);
            winter.regenerate(&winter_clock);
        }
        let s = spring.tiles[0].flowers.unwrap();
        let w = winter.tiles[0].flowers.unwrap();
        assert!(s.nectar > w.nectar + 1.0, "spring nectar {} should beat winter {}", s.nectar, w.nectar);
        assert!(w.nectar < 1.0, "apple blossom should be dormant in winter, got {}", w.nectar);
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
                    flowers: Some(patch),
                }],
                hive_pos: (0, 0),
                seed: 9,
                on_tasmania: false,
                flora_sites: vec![0],
                flora_month: None,
            }
        };
        // Day 16 ≈ January (midsummer), day 40 ≈ July (midwinter).
        let summer_clock = Clock { tick: 16 * TICKS_PER_DAY + 1000 };
        let winter_clock = Clock { tick: 40 * TICKS_PER_DAY + 1000 };
        assert_eq!(summer_clock.month(), Month::January);
        assert_eq!(winter_clock.month(), Month::July);

        let mut summer = make();
        let mut winter = make();
        for _ in 0..500 {
            summer.regenerate(&summer_clock);
            winter.regenerate(&winter_clock);
        }
        let s = summer.tiles[0].flowers.unwrap();
        let w = winter.tiles[0].flowers.unwrap();
        assert!(s.in_bloom(Month::January), "summer site should be in blossom");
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
                flowers: Some(patch),
            }],
            hive_pos: (0, 0),
            seed: 5,
            on_tasmania: false,
            flora_sites: vec![0],
            flora_month: None,
        };
        world.regenerate(&Clock { tick: 40 * TICKS_PER_DAY });
        assert!((world.tiles[0].flowers.unwrap().density - density).abs() < 1e-6);
    }
}

