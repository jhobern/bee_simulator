//! Named Tasmanian flora: bloom windows, forage character, look, and where on
//! the island each species grows (design §11.2 / §11.3). A flower patch carries
//! a [`Species`]; its month bloom curve drives how much nectar/pollen the patch
//! offers at any time of year (see [`super::world::World::regenerate`]), so the
//! forage landscape rises and falls with the real Tasmanian floral calendar —
//! wattle pollen in late winter, the leatherwood flow in high summer, and so on.

use serde::{Deserialize, Serialize};

use super::tasmania::Region;
use super::time::Month;

/// A flowering plant with its own season, forage character and appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Species {
    /// Tasmania's famous summer honey flow (west & south rainforest edges).
    Leatherwood,
    /// Pasture clover — a broad spring-to-autumn staple across farmland.
    WhiteClover,
    /// Tasmanian blue gum — autumn-to-spring nectar & pollen (Bruny heritage).
    BlueGum,
    /// Wild blackberry — a high-summer nectar weed found almost everywhere.
    Blackberry,
    /// Wattle/acacia — abundant late-winter pollen, almost no nectar.
    Wattle,
    /// Generic mixed wildflowers — a broad, unremarkable spring/summer filler.
    Wildflower,
    /// Apple blossom — Spreyton & the Huon orchards, early spring.
    AppleBlossom,
    /// Cherry blossom — the Huon Valley, early spring.
    CherryBlossom,
    /// Lavender rows — Bridestowe/Nabowla, high summer.
    Lavender,
    /// Opium poppy — the Midlands poppy country; pollen only, no nectar.
    Poppy,
    /// Ornamental tulips — Table Cape; a spring spectacle, little forage.
    Tulip,
}

/// The rough shape a patch takes on the ground, which drives how the forage
/// view portrays it: a single flowering tree, a low tangled bush, cultivated
/// crop rows, or an open wildflower meadow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrowthForm {
    /// A flowering tree — eucalypts, orchard trees, leatherwood, wattle.
    Tree,
    /// A low, wide tangled bush — the blackberry bramble.
    Bush,
    /// Neat cultivated rows of a crop — lavender, poppies, tulips.
    Rows,
    /// An open meadow of grass dotted with low flowers — clover, wildflowers.
    Meadow,
}

impl Species {
    pub fn name(self) -> &'static str {
        match self {
            Species::Leatherwood => "Leatherwood",
            Species::WhiteClover => "White clover",
            Species::BlueGum => "Blue gum",
            Species::Blackberry => "Blackberry",
            Species::Wattle => "Wattle",
            Species::Wildflower => "Wildflowers",
            Species::AppleBlossom => "Apple blossom",
            Species::CherryBlossom => "Cherry blossom",
            Species::Lavender => "Lavender",
            Species::Poppy => "Poppy",
            Species::Tulip => "Tulips",
        }
    }

    /// Blossom colour for the map and the resource side-view.
    pub fn color(self) -> (u8, u8, u8) {
        match self {
            Species::Leatherwood => (245, 245, 238), // creamy white
            Species::WhiteClover => (238, 238, 230),
            Species::BlueGum => (232, 240, 220),      // pale green-white
            Species::Blackberry => (225, 200, 225),   // pale mauve
            Species::Wattle => (245, 210, 60),        // golden
            Species::Wildflower => (240, 200, 90),
            Species::AppleBlossom => (250, 220, 228),  // blush pink-white
            Species::CherryBlossom => (250, 200, 214), // pink
            Species::Lavender => (150, 110, 210),      // purple
            Species::Poppy => (235, 70, 60),           // red
            Species::Tulip => (230, 90, 140),          // bright pink-red
        }
    }

    /// Blossom glyph in the resource side-view, so species read differently.
    pub fn glyph(self) -> char {
        match self {
            // Golden pollen sprays.
            Species::Wattle => '\u{2733}', // ✳
            // Cup-shaped garden blooms.
            Species::Poppy | Species::Tulip => '\u{273f}', // ✿
            // Lavender spikes.
            Species::Lavender => '\u{2660}', // ♠ (spike-like)
            // Orchard/tree blossom.
            Species::AppleBlossom | Species::CherryBlossom => '\u{273c}', // ✼
            // Everything else: a simple five-petal flower.
            _ => '\u{2740}', // ❀
        }
    }

    /// The shape this plant takes on the ground, driving how the forage view
    /// draws the scene (a tree, a bramble bush, cultivated rows, or a meadow).
    pub fn form(self) -> GrowthForm {
        match self {
            Species::Leatherwood
            | Species::BlueGum
            | Species::Wattle
            | Species::AppleBlossom
            | Species::CherryBlossom => GrowthForm::Tree,
            Species::Blackberry => GrowthForm::Bush,
            Species::Lavender | Species::Poppy | Species::Tulip => GrowthForm::Rows,
            Species::WhiteClover | Species::Wildflower => GrowthForm::Meadow,
        }
    }

    /// A subtle canopy tint for tree species, blended into the seasonal foliage
    /// so a wattle reads golden, a blue gum blue-grey, a leatherwood dark
    /// rainforest green, an orchard fresh spring green. `None` = plain green.
    pub fn canopy_tint(self) -> Option<(u8, u8, u8)> {
        match self {
            Species::Wattle => Some((156, 168, 66)),
            Species::BlueGum => Some((122, 152, 132)),
            Species::Leatherwood => Some((40, 92, 60)),
            Species::AppleBlossom | Species::CherryBlossom => Some((120, 168, 96)),
            _ => None,
        }
    }

    /// How much of the patch's yield is nectar vs pollen, and the overall
    /// richness, as `(nectar_share, pollen_share)` multipliers. Pollen-only
    /// plants (wattle, poppy) give almost no nectar.
    pub fn yield_shares(self) -> (f32, f32) {
        match self {
            Species::Leatherwood => (1.0, 0.15),
            Species::WhiteClover => (0.8, 0.25),
            Species::BlueGum => (0.7, 0.45),
            Species::Blackberry => (0.7, 0.2),
            Species::Wattle => (0.05, 0.9),
            Species::Wildflower => (0.6, 0.3),
            Species::AppleBlossom => (0.5, 0.5),
            Species::CherryBlossom => (0.5, 0.5),
            Species::Lavender => (0.85, 0.15),
            Species::Poppy => (0.0, 0.85),
            Species::Tulip => (0.05, 0.1),
        }
    }

    /// The month this species peaks, as a 0-based index (Jan = 0), plus the
    /// half-width of its bloom window in months (yield falls to zero this many
    /// months either side of the peak).
    fn window(self) -> (f32, f32) {
        match self {
            Species::Leatherwood => (0.5, 1.6),   // Dec–Feb
            Species::WhiteClover => (0.0, 2.6),   // Oct–Mar (broad)
            Species::BlueGum => (6.0, 2.6),       // May–Sep
            Species::Blackberry => (0.5, 1.6),    // Dec–Feb
            Species::Wattle => (7.0, 1.6),        // Jul–Sep
            Species::Wildflower => (10.5, 3.0),   // Sep–Feb (broad)
            Species::AppleBlossom => (8.5, 2.0),  // Aug–Nov
            Species::CherryBlossom => (8.5, 2.0), // Aug–Nov
            Species::Lavender => (11.5, 1.3),     // Dec–Jan
            Species::Poppy => (10.5, 1.3),        // Nov–Dec
            Species::Tulip => (8.5, 2.0),         // Aug–Nov
        }
    }

    /// How strongly this species is in bloom in `month` (0 = dormant, 1 = full
    /// flower), a linear window peaking at its season and tapering to nothing at
    /// the window edges. Months wrap around the year.
    pub fn bloom(self, month: Month) -> f32 {
        let (peak, half) = self.window();
        let m = (month as usize) as f32;
        let raw = (m - peak).abs();
        let dist = raw.min(12.0 - raw); // shortest way round the calendar
        (1.0 - dist / half).clamp(0.0, 1.0)
    }
}

/// The weighted mix of species that grows in a climate region. World-gen draws
/// each flowering tile's species from its region's list (landmark localities
/// override this with their signature crop, see [`landmark_species`]).
pub fn region_flora(region: Region) -> &'static [(Species, f32)] {
    use Species::*;
    match region {
        // Cool, wet rainforest edges: leatherwood country.
        Region::WestCoast => &[
            (Leatherwood, 0.45),
            (BlueGum, 0.2),
            (Wildflower, 0.2),
            (Wattle, 0.15),
        ],
        // Cold uplands: sparse, hardy wildflowers and wattle.
        Region::Highlands => &[(Wildflower, 0.5), (Wattle, 0.3), (WhiteClover, 0.2)],
        // Farmed interior: clover pasture, blackberry, wattle, and enough blue
        // gum to carry a colony through the winter months.
        Region::Midlands => &[
            (WhiteClover, 0.35),
            (Blackberry, 0.2),
            (Wattle, 0.15),
            (Wildflower, 0.15),
            (BlueGum, 0.15),
        ],
        // Warm dry coast: clover, blackberry, blue gum.
        Region::EastCoast => &[
            (WhiteClover, 0.3),
            (Blackberry, 0.25),
            (BlueGum, 0.2),
            (Wattle, 0.15),
            (Wildflower, 0.1),
        ],
        // Southern orchards & forests: apples, blue gum, leatherwood, clover.
        Region::South => &[
            (BlueGum, 0.3),
            (WhiteClover, 0.2),
            (Leatherwood, 0.2),
            (Blackberry, 0.1),
            (Wildflower, 0.1),
            (Wattle, 0.1),
        ],
        // Maritime islands: clover pasture, blue gum, coastal wildflowers.
        Region::BassStrait => &[
            (WhiteClover, 0.4),
            (BlueGum, 0.25),
            (Wildflower, 0.2),
            (Wattle, 0.15),
        ],
    }
}

/// What share of a landmark locality's flowering tiles carry its signature crop.
/// The remainder fall back to the regional mix, so an orchard has hedgerow and
/// pasture between its rows. A pure monoculture looks spectacular for the three
/// weeks it is in flower and is a dead zone for the rest of the year, which is
/// punishing when the player's first apiary sits inside one.
pub const LANDMARK_PURITY: f32 = 0.7;

/// Whether a flowering tile inside a landmark footprint grows the signature crop
/// rather than the regional mix. Driven by the tile's stable flora seed (not the
/// world-gen RNG stream) so world-gen and every later seasonal reseat agree on
/// which tiles are orchard and which are hedgerow.
pub fn landmark_applies(tile_seed: u64) -> bool {
    let mut z = tile_seed ^ 0x517C_C1B7_2722_0A95;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z >> 11) as f64 / (1u64 << 53) as f64) < LANDMARK_PURITY as f64
}

/// The signature crops seeded at the named landmark localities (design §11.3),/// as `(lon, lat, species, radius_in_native_tiles)`. World-gen gives flowering
/// tiles within `radius` (× `TAS_SCALE`) of a landmark that species, so Spreyton
/// really is a sea of apple blossom and Bridestowe a block of lavender. Radii
/// are in baked-mask tiles; the mask is currently 574×340 (≈0.7 km/tile), so
/// e.g. 12 ≈ an 8 km-wide bloom.
pub const LANDMARKS: &[(f32, f32, Species, i32)] = &[
    (146.32, -41.25, Species::AppleBlossom, 48), // Spreyton
    (147.05, -43.03, Species::AppleBlossom, 48), // Huon Valley (apples + cherries)
    (147.05, -43.03, Species::CherryBlossom, 32), // Huon Valley
    (145.72, -40.94, Species::Tulip, 24),        // Table Cape
    (147.42, -41.19, Species::Lavender, 32),     // Bridestowe / Nabowla
    (147.05, -42.03, Species::Poppy, 48),        // Midlands poppy country
    (147.31, -43.38, Species::BlueGum, 48),      // Bruny Island
];

/// The default species mix for the procedural (non-Tasmania) island, which has
/// no climate regions.
pub fn procedural_flora() -> &'static [(Species, f32)] {
    use Species::*;
    &[
        (Wildflower, 0.4),
        (WhiteClover, 0.25),
        (Blackberry, 0.15),
        (Wattle, 0.12),
        (BlueGum, 0.08),
    ]
}

/// Pick a species from a weighted list given a roll in 0..1.
pub fn pick_species(menu: &[(Species, f32)], roll: f32) -> Species {
    let total: f32 = menu.iter().map(|(_, w)| w).sum();
    let mut acc = 0.0;
    let target = roll * total;
    for &(sp, w) in menu {
        acc += w;
        if target < acc {
            return sp;
        }
    }
    menu.last().map(|(s, _)| *s).unwrap_or(Species::Wildflower)
}

/// Pick a species from `menu` restricted to trees (`want_tree = true`) or to
/// ground plants (`false`). Forest tiles grow trees (wattle, leatherwood, blue
/// gum); meadow/grass tiles grow low flowers (clover, blackberry, wildflower),
/// so a tree species never turns up sitting in open pasture. Falls back to the
/// unrestricted pick if the region menu has none of the requested form.
pub fn pick_species_form(menu: &[(Species, f32)], roll: f32, want_tree: bool) -> Species {
    let filtered: Vec<(Species, f32)> = menu
        .iter()
        .copied()
        .filter(|(s, _)| matches!(s.form(), GrowthForm::Tree) == want_tree)
        .collect();
    if filtered.is_empty() {
        return pick_species(menu, roll);
    }
    pick_species(&filtered, roll)
}

/// How many staggered-window plants a single flowering tile can carry across
/// the year. A tile picks this many species from its region menu and presents
/// whichever is most in bloom each month, so one field can show (say) apple
/// blossom in spring, blackberry in summer and be bare in winter.
pub const MAX_TILE_PLANTS: usize = 3;

/// Cheap deterministic PRNG (SplitMix64). The seasonal flora pass revisits
/// hundreds of thousands of flowering tiles every time the calendar month rolls
/// over — far too many to spin up a full ChaCha [`rand::rngs::StdRng`] per tile
/// — so its per-tile draws use this instead.
pub(crate) fn splitmix(state: &mut u64) -> u32 {
    *state = state.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    ((z ^ (z >> 31)) >> 32) as u32
}

/// A deterministic pseudo-random `f32` in `[0, 1)` drawn from `state`.
pub(crate) fn frac(state: &mut u64) -> f32 {
    (splitmix(state) >> 8) as f32 / (1u32 << 24) as f32
}

/// The species a flowering tile presents in `month`. The tile draws a fixed set
/// of up to [`MAX_TILE_PLANTS`] species from `menu` (restricted to trees when
/// `want_tree`, matching the tile's terrain) using `seed`, then shows whichever
/// of them is most in bloom this month. `seed` fixes the draw so a given tile
/// cycles the same blossoms every year. Returns `None` only if `menu` is empty.
pub fn seasonal_species(
    menu: &[(Species, f32)],
    seed: u64,
    want_tree: bool,
    month: Month,
) -> Option<Species> {
    // Restrict to the tile's growth form so a forest tile only ever shows
    // trees and a meadow only ground flowers; fall back to the whole menu if
    // the region has none of that form (as `pick_species_form` does).
    let mut pool: [(Species, f32); 16] = [(Species::Wildflower, 0.0); 16];
    let mut plen = 0;
    for &(s, w) in menu {
        if matches!(s.form(), GrowthForm::Tree) == want_tree && plen < pool.len() {
            pool[plen] = (s, w);
            plen += 1;
        }
    }
    if plen == 0 {
        for &(s, w) in menu {
            if plen < pool.len() {
                pool[plen] = (s, w);
                plen += 1;
            }
        }
    }
    if plen == 0 {
        return None;
    }

    // Draw up to MAX_TILE_PLANTS distinct species, weighted, without
    // replacement.
    let mut state = seed;
    let mut chosen: [Species; MAX_TILE_PLANTS] = [pool[0].0; MAX_TILE_PLANTS];
    let mut clen = 0;
    let draws = MAX_TILE_PLANTS.min(plen);
    for _ in 0..draws {
        let total: f32 = pool[..plen].iter().map(|(_, w)| w).sum();
        if total <= 0.0 {
            break;
        }
        let target = frac(&mut state) * total;
        let mut acc = 0.0;
        let mut pick = plen - 1;
        for (j, &(_, w)) in pool[..plen].iter().enumerate() {
            acc += w;
            if target < acc {
                pick = j;
                break;
            }
        }
        chosen[clen] = pool[pick].0;
        clen += 1;
        for j in pick..plen - 1 {
            pool[j] = pool[j + 1];
        }
        plen -= 1;
    }
    if clen == 0 {
        return None;
    }

    // Present whichever drawn species is most in bloom now; ties keep the
    // first (highest-weight) draw, so off-season the tile shows a stable bare
    // plant.
    let mut best = chosen[0];
    let mut best_bloom = best.bloom(month);
    for &s in &chosen[1..clen] {
        let b = s.bloom(month);
        if b > best_bloom {
            best = s;
            best_bloom = b;
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bloom_windows_peak_in_their_season() {
        // Wattle floods pollen in late winter, nothing at midsummer.
        assert!(Species::Wattle.bloom(Month::August) > 0.8);
        assert_eq!(Species::Wattle.bloom(Month::January), 0.0);
        // Leatherwood is a high-summer flow.
        assert!(Species::Leatherwood.bloom(Month::January) > 0.6);
        assert_eq!(Species::Leatherwood.bloom(Month::July), 0.0);
        // Apple blossom peaks in spring (Sep–Oct).
        assert!(Species::AppleBlossom.bloom(Month::September) > 0.6);
        assert_eq!(Species::AppleBlossom.bloom(Month::March), 0.0);
    }

    #[test]
    fn poppy_and_wattle_are_pollen_only() {
        assert_eq!(Species::Poppy.yield_shares().0, 0.0, "poppy gives no nectar");
        assert!(Species::Wattle.yield_shares().0 < 0.1, "wattle nectar is negligible");
        assert!(Species::Poppy.yield_shares().1 > 0.5, "poppy is rich in pollen");
    }

    #[test]
    fn growth_form_matches_the_plant() {
        assert_eq!(Species::AppleBlossom.form(), GrowthForm::Tree);
        assert_eq!(Species::Leatherwood.form(), GrowthForm::Tree);
        assert_eq!(Species::Blackberry.form(), GrowthForm::Bush);
        assert_eq!(Species::Lavender.form(), GrowthForm::Rows);
        assert_eq!(Species::Poppy.form(), GrowthForm::Rows);
        assert_eq!(Species::WhiteClover.form(), GrowthForm::Meadow);
        // Tree species carry a canopy tint; ground plants don't.
        assert!(Species::Wattle.canopy_tint().is_some());
        assert!(Species::WhiteClover.canopy_tint().is_none());
    }

    #[test]
    fn region_and_procedural_menus_are_non_empty() {
        for r in [
            Region::WestCoast,
            Region::Highlands,
            Region::Midlands,
            Region::EastCoast,
            Region::South,
            Region::BassStrait,
        ] {
            assert!(!region_flora(r).is_empty());
        }
        assert!(!procedural_flora().is_empty());
    }

    #[test]
    fn seasonal_species_tracks_the_calendar() {
        use Species::*;
        // Two trees with well-separated windows: wattle floods in late winter,
        // leatherwood in high summer.
        let menu = [(Wattle, 1.0f32), (Leatherwood, 1.0f32)];
        let seed = 0x1234_5678;
        assert_eq!(seasonal_species(&menu, seed, true, Month::August), Some(Wattle));
        assert_eq!(seasonal_species(&menu, seed, true, Month::January), Some(Leatherwood));
        // Deterministic: the same tile answers the same way every time.
        assert_eq!(
            seasonal_species(&menu, seed, true, Month::August),
            seasonal_species(&menu, seed, true, Month::August),
        );
    }

    #[test]
    fn seasonal_species_respects_growth_form() {
        use Species::*;
        // A ground (non-tree) tile never shows a tree species while the menu
        // still holds a ground plant.
        let menu = [(Wattle, 0.8f32), (WhiteClover, 0.2f32)];
        let ground = seasonal_species(&menu, 7, false, Month::December).unwrap();
        assert_eq!(ground.form(), GrowthForm::Meadow);
        // ...and a wooded tile takes the tree.
        let tree = seasonal_species(&menu, 7, true, Month::August).unwrap();
        assert_eq!(tree, Wattle);
    }
}
