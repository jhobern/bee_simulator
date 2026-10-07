//! The world's hexagonal grid.
//!
//! The map is a grid of **flat-top hexagons** stored in the familiar row-major
//! `(col, row)` array (see [`super::world::World::idx`]) using the standard
//! *odd-q* offset layout: columns run straight down and odd columns sit half a
//! hex lower, so the map reads as a rectangle rather than a sheared rhombus.
//!
//! Storage coordinates are only an *addressing* scheme, though. All geometry —
//! distances, flight paths, fog of war, forage ranges — happens in the
//! continuous **world space** of [`center`], where hex centres are laid out as
//! the picture actually draws them and every hex is exactly `1.0` from each of
//! its six neighbours. That normalisation means tile-unit tunings (flight
//! speeds, forage radii) carry their old meaning across from the square grid.
//!
//! Three coordinate systems, then:
//!
//! * **offset** `(col, row)` — array storage, what the rest of the game passes
//!   around as a "tile".
//! * **cube** `(x, y, z)` with `x + y + z == 0` — the maths coordinate; grid
//!   distance, neighbours and rings are trivial here.
//! * **world space** [`Vec2`] — continuous positions (bees, flight segments).
//!
//! The two front-ends then differ only in how they *draw* world space: the GUI
//! maps it linearly onto real hexagons, while the TUI rasterises it back into
//! character cells.

use crate::geometry::Vec2;

/// Horizontal distance between adjacent hex columns in world space.
///
/// With neighbour-to-neighbour spacing normalised to `1.0`, a flat-top hex has
/// centre-to-corner radius `1/√3`, so columns step `1.5 / √3 = √3 / 2` apart
/// while rows step a full `1.0`.
pub const COL_STEP: f32 = 0.866_025_4;

/// Inverse of [`COL_STEP`] (`2 / √3`), for world space → hex maths.
const INV_COL_STEP: f32 = 1.154_700_5;

/// Radius of the inscribed circle of a hex in world space: half the
/// centre-to-centre spacing. A segment stepping less than this can never skip
/// clean over a hex.
pub const INRADIUS: f32 = 0.5;

/// A hex in cube coordinates, where `x + y + z == 0`. Grid distance, neighbours
/// and rings are all simple here, which is why every non-trivial hex operation
/// converts into cube space, does its work, and converts back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cube {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Cube {
    pub fn new(x: i32, y: i32, z: i32) -> Self {
        debug_assert_eq!(x + y + z, 0, "cube coordinates must sum to zero");
        Self { x, y, z }
    }

    /// Grid distance in hexes: the number of steps between the two cells.
    pub fn distance(self, other: Cube) -> i32 {
        ((self.x - other.x).abs() + (self.y - other.y).abs() + (self.z - other.z).abs()) / 2
    }
}

/// The six cube directions, in a fixed order so any iteration built on them is
/// deterministic.
const CUBE_DIRS: [(i32, i32, i32); 6] = [
    (1, -1, 0),
    (1, 0, -1),
    (0, 1, -1),
    (-1, 1, 0),
    (-1, 0, 1),
    (0, -1, 1),
];

/// Offset `(col, row)` → cube.
pub fn to_cube(col: i32, row: i32) -> Cube {
    let x = col;
    // Odd columns are pushed half a hex *down*, so undo that as whole rows.
    let z = row - (col - (col & 1)) / 2;
    Cube { x, y: -x - z, z }
}

/// Cube → offset `(col, row)`.
pub fn to_offset(c: Cube) -> (i32, i32) {
    (c.x, c.z + (c.x - (c.x & 1)) / 2)
}

/// Grid distance in hexes between two tiles — the number of cells a bee would
/// step through walking from one to the other. Use this wherever the square
/// grid used a Chebyshev/Euclidean tile distance for *neighbourhood* tests;
/// for travel time and forage range, measure in world space instead
/// ([`center`] plus [`Vec2::dist`]), which is what bees actually fly.
pub fn distance(a: (i32, i32), b: (i32, i32)) -> i32 {
    to_cube(a.0, a.1).distance(to_cube(b.0, b.1))
}

/// The six tiles sharing an edge with `(col, row)`, in a fixed order. Unlike
/// the square grid there is no distinction between "orthogonal" and "diagonal"
/// neighbours: every neighbour is exactly one step, and exactly `1.0` away in
/// world space.
pub fn neighbors(col: i32, row: i32) -> [(i32, i32); 6] {
    let c = to_cube(col, row);
    CUBE_DIRS.map(|(dx, dy, dz)| {
        to_offset(Cube {
            x: c.x + dx,
            y: c.y + dy,
            z: c.z + dz,
        })
    })
}

/// Every tile within `radius` steps of `(col, row)`, centre included, in a
/// deterministic order (`radius == 0` yields just the centre). This is the hex
/// counterpart of the square grid's `for dy in -r..=r { for dx in -r..=r }`
/// disc scans.
pub fn disc(col: i32, row: i32, radius: i32) -> Vec<(i32, i32)> {
    let c = to_cube(col, row);
    let mut out = Vec::with_capacity((3 * radius * (radius + 1) + 1).max(1) as usize);
    for dx in -radius..=radius {
        let lo = (-radius).max(-dx - radius);
        let hi = radius.min(-dx + radius);
        for dy in lo..=hi {
            let dz = -dx - dy;
            out.push(to_offset(Cube {
                x: c.x + dx,
                y: c.y + dy,
                z: c.z + dz,
            }));
        }
    }
    out
}

/// The tiles exactly `radius` steps from `(col, row)`, walking the ring in a
/// fixed order. `radius == 0` yields just the centre.
pub fn ring(col: i32, row: i32, radius: i32) -> Vec<(i32, i32)> {
    if radius <= 0 {
        return vec![(col, row)];
    }
    let c = to_cube(col, row);
    // Start on the ring, then walk each of the six sides.
    let (sx, sy, sz) = CUBE_DIRS[4];
    let mut cur = Cube {
        x: c.x + sx * radius,
        y: c.y + sy * radius,
        z: c.z + sz * radius,
    };
    let mut out = Vec::with_capacity(6 * radius as usize);
    for &(dx, dy, dz) in CUBE_DIRS.iter() {
        for _ in 0..radius {
            out.push(to_offset(cur));
            cur = Cube {
                x: cur.x + dx,
                y: cur.y + dy,
                z: cur.z + dz,
            };
        }
    }
    out
}

/// World-space centre of tile `(col, row)`: the point a bee sitting on this
/// tile occupies, and (scaled and panned) the pixel the GUI draws the hex at.
pub fn center(col: i32, row: i32) -> Vec2 {
    Vec2::new(col as f32 * COL_STEP, row as f32 + 0.5 * (col & 1) as f32)
}

/// A tile converts into the world-space point at its centre, so the many
/// `tile.into()` call sites across the simulation keep reading naturally.
impl From<(i32, i32)> for Vec2 {
    fn from(v: (i32, i32)) -> Self {
        center(v.0, v.1)
    }
}

/// The tile whose hexagon contains world-space point `p`.
///
/// This is the hex grid's replacement for the square grid's `pos as i32`: it is
/// what decides which cell a bee is over, and therefore which cell its flight
/// reveals and forages. Because the GUI draws the very same hexagons, what the
/// player sees under a bee is now exactly the tile the simulation credits it to.
pub fn hex_at(p: Vec2) -> (i32, i32) {
    let q = INV_COL_STEP * p.x;
    let r = -0.5 * INV_COL_STEP * p.x + p.y;
    to_offset(cube_round(q, -q - r, r))
}

/// Round fractional cube coordinates to the nearest whole hex, preserving the
/// `x + y + z == 0` invariant by re-deriving whichever component moved furthest.
fn cube_round(x: f32, y: f32, z: f32) -> Cube {
    let (mut rx, mut ry, mut rz) = (x.round(), y.round(), z.round());
    let (dx, dy, dz) = ((rx - x).abs(), (ry - y).abs(), (rz - z).abs());
    if dx > dy && dx > dz {
        rx = -ry - rz;
    } else if dy > dz {
        ry = -rx - rz;
    } else {
        rz = -rx - ry;
    }
    Cube {
        x: rx as i32,
        y: ry as i32,
        z: rz as i32,
    }
}

/// A straight run of hexes from `a` to `b` (both tiles), used to fill any gap
/// left by sampling. Standard cube interpolation, nudged off exact edge ties so
/// the choice is stable rather than flapping between the two cells.
fn cube_line(a: (i32, i32), b: (i32, i32), out: &mut Vec<(i32, i32)>) {
    let (ca, cb) = (to_cube(a.0, a.1), to_cube(b.0, b.1));
    let n = ca.distance(cb);
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let lerp = |p: i32, q: i32| p as f32 + (q - p) as f32 * t;
        let h = cube_round(
            lerp(ca.x, cb.x) + 1e-6,
            lerp(ca.y, cb.y) + 2e-6,
            lerp(ca.z, cb.z) - 3e-6,
        );
        out.push(to_offset(h));
    }
}

/// Every tile the world-space segment `a`→`b` passes over, in order, starting
/// with the tile holding `a` and ending with the tile holding `b`, with no
/// repeats back to back and no gaps (consecutive entries are always
/// neighbours).
///
/// This is what draws the fog-of-war trail behind a flying bee, so it must
/// track the real path rather than merely connect its ends: the segment is
/// sampled finer than a hex's inscribed circle, so no cell the bee crosses is
/// skipped, and any sample-to-sample jump is bridged with [`cube_line`] so the
/// trail is a connected band. Deterministic: tiles come out in a fixed order
/// along the segment.
pub fn line(a: Vec2, b: Vec2, out: &mut Vec<(i32, i32)>) {
    let start = hex_at(a);
    out.push(start);
    let end = hex_at(b);
    if start == end {
        return;
    }
    let steps = ((a.dist(b) / (INRADIUS * 0.5)).ceil() as i32).max(1);
    let mut cur = start;
    for i in 1..=steps {
        let p = a.lerp(b, i as f32 / steps as f32);
        let h = hex_at(p);
        if h == cur {
            continue;
        }
        if distance(cur, h) > 1 {
            cube_line(cur, h, out);
        } else {
            out.push(h);
        }
        cur = h;
    }
    if cur != end {
        cube_line(cur, end, out);
    }
}

/// The hexes a *disc* of world-space radius `r` about `p` touches, as an
/// inclusive `(min_col, min_row, max_col, max_row)` bounding box in storage
/// coordinates. Lets scans over a forage radius stride a tight window of the
/// tile array before testing each candidate exactly.
pub fn bounds_of_disc(p: Vec2, r: f32) -> (i32, i32, i32, i32) {
    let (x0, x1) = (p.x - r, p.x + r);
    let (y0, y1) = (p.y - r, p.y + r);
    (
        (x0 / COL_STEP).floor() as i32 - 1,
        y0.floor() as i32 - 1,
        (x1 / COL_STEP).ceil() as i32 + 1,
        y1.ceil() as i32 + 1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_and_cube_round_trip() {
        for col in -20..20 {
            for row in -20..20 {
                let c = to_cube(col, row);
                assert_eq!(c.x + c.y + c.z, 0, "cube invariant at ({col},{row})");
                assert_eq!(to_offset(c), (col, row));
            }
        }
    }

    #[test]
    fn neighbours_are_one_step_and_unit_distance_apart() {
        for col in -5..5 {
            for row in -5..5 {
                let here = center(col, row);
                let ns = neighbors(col, row);
                for n in ns {
                    assert_eq!(distance((col, row), n), 1, "({col},{row}) -> {n:?}");
                    let d = here.dist(center(n.0, n.1));
                    assert!((d - 1.0).abs() < 1e-4, "world distance {d} for {n:?}");
                }
                // Six distinct neighbours, none of them the centre.
                let mut sorted = ns.to_vec();
                sorted.sort();
                sorted.dedup();
                assert_eq!(sorted.len(), 6);
                assert!(!sorted.contains(&(col, row)));
            }
        }
    }

    #[test]
    fn hex_at_recovers_the_tile_from_its_centre_and_its_interior() {
        for col in -12..12 {
            for row in -12..12 {
                assert_eq!(hex_at(center(col, row)), (col, row));
                // Points well inside the inscribed circle belong to the same hex.
                for (dx, dy) in [(0.3, 0.0), (-0.3, 0.0), (0.0, 0.4), (0.2, 0.2)] {
                    let c = center(col, row);
                    assert_eq!(hex_at(Vec2::new(c.x + dx, c.y + dy)), (col, row));
                }
            }
        }
    }

    #[test]
    fn distance_is_symmetric_and_matches_a_walk() {
        let a = (3, 4);
        for col in -8..8 {
            for row in -8..8 {
                let b = (col, row);
                assert_eq!(distance(a, b), distance(b, a));
                // Walking a greedy step toward the target always closes the gap
                // by exactly one, so grid distance really is a step count.
                let d = distance(a, b);
                if d > 0 {
                    let best = neighbors(a.0, a.1)
                        .iter()
                        .map(|&n| distance(n, b))
                        .min()
                        .unwrap();
                    assert_eq!(best, d - 1);
                }
            }
        }
    }

    #[test]
    fn disc_and_ring_agree_with_distance() {
        for radius in 0..5 {
            let d = disc(2, -3, radius);
            let mut sorted = d.clone();
            sorted.sort();
            sorted.dedup();
            assert_eq!(sorted.len(), d.len(), "disc has duplicates at r={radius}");
            assert_eq!(d.len(), (3 * radius * (radius + 1) + 1) as usize);
            for t in &d {
                assert!(distance((2, -3), *t) <= radius);
            }
            let r = ring(2, -3, radius);
            for t in &r {
                assert_eq!(distance((2, -3), *t), radius);
            }
            assert_eq!(r.len(), if radius == 0 { 1 } else { 6 * radius as usize });
        }
    }

    #[test]
    fn line_is_connected_gapless_and_follows_the_segment() {
        let cases = [
            ((0, 0), (7, 3)),
            ((0, 0), (0, 9)),
            ((5, 5), (-4, 2)),
            ((-3, 6), (6, -6)),
            ((2, 2), (2, 2)),
        ];
        for (a, b) in cases {
            let (pa, pb) = (center(a.0, a.1), center(b.0, b.1));
            let mut path = Vec::new();
            line(pa, pb, &mut path);
            assert_eq!(path.first().copied(), Some(a));
            assert_eq!(path.last().copied(), Some(b));
            for w in path.windows(2) {
                assert_eq!(distance(w[0], w[1]), 1, "gap or repeat in {path:?}");
            }
            // Every tile on the trail really is under the flight path.
            for t in &path {
                let c = center(t.0, t.1);
                let ab = Vec2::new(pb.x - pa.x, pb.y - pa.y);
                let len2 = ab.x * ab.x + ab.y * ab.y;
                let t_on = if len2 > 0.0 {
                    (((c.x - pa.x) * ab.x + (c.y - pa.y) * ab.y) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let near = pa.lerp(pb, t_on);
                assert!(near.dist(c) <= 0.6, "{t:?} is not near the segment");
            }
        }
    }

    #[test]
    fn line_covers_every_hex_a_short_hop_crosses() {
        // A partial, mid-flight segment (not centre to centre) still reveals the
        // cells it passes over rather than only its endpoints.
        let a = Vec2::new(0.1, 0.2);
        let b = Vec2::new(2.4, 1.1);
        let mut path = Vec::new();
        line(a, b, &mut path);
        assert_eq!(path.first().copied(), Some(hex_at(a)));
        assert_eq!(path.last().copied(), Some(hex_at(b)));
        // Densely sampling the same segment must not turn up a tile the trail
        // missed.
        for i in 0..=500 {
            let p = a.lerp(b, i as f32 / 500.0);
            assert!(path.contains(&hex_at(p)), "missed {:?}", hex_at(p));
        }
    }

    #[test]
    fn disc_bounds_cover_the_disc() {
        let p = Vec2::new(4.2, -1.3);
        let r = 3.5;
        let (x0, y0, x1, y1) = bounds_of_disc(p, r);
        for t in disc(hex_at(p).0, hex_at(p).1, 3) {
            if center(t.0, t.1).dist(p) <= r {
                assert!(
                    t.0 >= x0 && t.0 <= x1 && t.1 >= y0 && t.1 <= y1,
                    "{t:?} outside bounds"
                );
            }
        }
    }
}
