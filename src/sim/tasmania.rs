//! The baked Tasmania land mask.
//!
//! `tasmania_mask.bin` is generated offline from Natural Earth's public-domain
//! `ne_10m_land` polygons (see the design doc §11.5). It frames the whole state
//! — the main island plus Bruny in the south and King & Flinders out in Bass
//! Strait — as a bit-packed land/ocean grid. The bytes are `include_bytes!`'d
//! straight into the binary; the grid is turned into real terrain at world-gen
//! time (see [`super::world::World::tasmania`]), so nothing here bloats a save.

/// Columns/rows of the baked grid. These MUST match the header written into
/// `tasmania_mask.bin`; [`land_mask`] asserts it at load.
pub const TAS_COLS: i32 = 287;
pub const TAS_ROWS: i32 = 170;

/// Geographic bounding box the grid spans (degrees). Column 0 is the western
/// edge, row 0 the northern edge. Used to map real lat/lon landmark coordinates
/// onto tiles (regions and named flora in later phases).
pub const TAS_N: f32 = -39.5;
pub const TAS_S: f32 = -43.75;
pub const TAS_W: f32 = 143.7;
pub const TAS_E: f32 = 148.5;

static MASK_BYTES: &[u8] = include_bytes!("tasmania_mask.bin");

/// Unpack the embedded, bit-packed land mask into a row-major `bool` grid of
/// `TAS_COLS * TAS_ROWS` tiles (`true` = land).
pub fn land_mask() -> Vec<bool> {
    debug_assert_eq!(&MASK_BYTES[0..4], b"TASM", "bad Tasmania mask magic");
    let cols = u16::from_le_bytes([MASK_BYTES[4], MASK_BYTES[5]]) as i32;
    let rows = u16::from_le_bytes([MASK_BYTES[6], MASK_BYTES[7]]) as i32;
    debug_assert_eq!((cols, rows), (TAS_COLS, TAS_ROWS), "mask grid size drifted");
    let bits = &MASK_BYTES[8..];
    let n = (cols * rows) as usize;
    let mut out = vec![false; n];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = (bits[i >> 3] >> (7 - (i & 7))) & 1 == 1;
    }
    out
}

/// Map a geographic coordinate to its tile on the Tasmania grid, clamped to the
/// grid. Landmark localities are specified in lat/lon (design §11.3); this is
/// how they find their home tile.
pub fn tile_of_lonlat(lon: f32, lat: f32) -> (i32, i32) {
    let c = ((lon - TAS_W) / (TAS_E - TAS_W) * TAS_COLS as f32).floor() as i32;
    let r = ((lat - TAS_N) / (TAS_S - TAS_N) * TAS_ROWS as f32).floor() as i32;
    (c.clamp(0, TAS_COLS - 1), r.clamp(0, TAS_ROWS - 1))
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
        assert!(land > 10_000, "too little land: {land}");
        assert!(land < (TAS_COLS * TAS_ROWS) as usize / 2, "too much land: {land}");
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
    }
}
