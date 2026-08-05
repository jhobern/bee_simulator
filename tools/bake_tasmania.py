#!/usr/bin/env python3
"""Bake the Tasmania land + inland-water masks from Natural Earth vectors.

This is the reproducible offline tool that produces the two static assets the
game embeds with `include_bytes!`:

  * ``src/sim/tasmania_mask.bin``  -- land / ocean       (magic ``TASM``)
  * ``src/sim/tasmania_water.bin`` -- inland rivers+lakes (magic ``TASW``)

Both are bit-packed, row-major (bit ``y*cols + x``, MSB first) with a shared
8-byte header: 4 magic bytes + ``u16`` cols + ``u16`` rows (little-endian). The
game upsamples them ``TAS_SCALE``x at load, so re-baking at a higher ``--cols``/
``--rows`` is the one-command way to add coastline/river detail for a bigger
playable grid (see design doc 11.5).

Data (all public domain, Natural Earth 1:10m physical):
  * ne_10m_land                       -- land polygons
  * ne_10m_lakes                      -- lake polygons (Gordon, Pedder, ...)
  * ne_10m_rivers_lake_centerlines    -- major rivers incl. Tamar + Derwent
  * ne_10m_rivers_australia           -- finer AU rivers (Gordon, Arthur, ...)

Requires: pyshp, shapely.

Example (matches the checked-in assets):
  python tools/bake_tasmania.py \
      --land        data/ne_10m_land/ne_10m_land \
      --lakes       data/ne_10m_lakes/ne_10m_lakes \
      --rivers      data/ne_10m_rivers_lake_centerlines/ne_10m_rivers_lake_centerlines \
      --rivers      data/ne_10m_rivers_australia/ne_10m_rivers_australia \
      --out-land    src/sim/tasmania_mask.bin \
      --out-water   src/sim/tasmania_water.bin \
      --cols 574 --rows 340 \
      --bbox 143.7 -43.75 148.5 -39.5
"""

import argparse
import math
import struct

import shapefile  # pyshp
from shapely.geometry import Point, Polygon, shape
from shapely.ops import unary_union
from shapely.prepared import prep


# Tasmania's Central Plateau lake district is absent from Natural Earth 1:10m
# (that source only carries Lake Gordon + Lake Pedder in the frame), which left
# the highlands with no reachable water for the bees' nest cooling. These are
# hand-digitised approximate outlines (centre lon/lat, semi-major & semi-minor
# axes in km, and the major-axis bearing in degrees CCW from east) for the major
# highland lakes so the plateau has water within foraging range. Shapes are
# stylised ellipses -- good enough at the ~0.35 km/tile grid resolution.
HIGHLAND_LAKES = [
    # name              clon     clat     a_km  b_km  rot
    ("Great Lake",      146.72, -41.87,  11.0,  6.0, 100.0),
    ("Arthurs Lake",    146.90, -41.97,   5.0,  4.0, 110.0),
    ("Woods Lake",      147.00, -42.03,   3.0,  2.0,  90.0),
    ("Lake Sorell",     147.17, -42.10,   4.5,  3.5,   0.0),
    ("Lake Crescent",   147.13, -42.16,   3.5,  2.0,  20.0),
    ("Lake Echo",       146.62, -42.20,   5.5,  1.5, 110.0),
    ("Lake St Clair",   146.18, -42.11,   8.0,  1.3, 125.0),
    ("Lake King Wm",    146.14, -42.23,   5.0,  1.5, 100.0),
    ("Lake Augusta",    146.55, -41.83,   3.5,  2.0,  30.0),
    ("Western Lakes",   146.46, -41.75,   2.5,  1.8,   0.0),
    ("Bronte Lagoon",   146.50, -42.08,   2.5,  1.5,  90.0),
    ("Dee Lagoon",      146.62, -42.30,   2.0,  1.5,   0.0),
    # North-west highlands: Mersey/Forth hydro lakes + Cradle Mountain tarns.
    ("Lake Rowallan",   146.25, -41.73,   4.0,  1.0, 100.0),
    ("Lake Mackenzie",  146.35, -41.68,   2.5,  2.0,   0.0),
    ("Lake Cethana",    146.08, -41.52,   3.0,  1.0,  95.0),
    ("Lake Barrington", 146.15, -41.44,   4.0,  1.0, 110.0),
    ("Cradle tarns",    145.96, -41.66,   2.0,  1.5,   0.0),
    # Launceston: Lake Trevallyn, the South Esk reservoir feeding Cataract Gorge.
    ("Lake Trevallyn",  147.09, -41.46,   1.6,  0.5,  60.0),
]


def _hash01(x):
    """Deterministic pseudo-random value in [0, 1) (classic sin-hash)."""
    return (math.sin(x) * 43758.5453) % 1.0


def _blob(clon, clat, off_x_km, off_y_km, a_km, b_km, rot_deg, seed, harmonics, n):
    """One wobbly ellipse in the lake's local km frame, offset by
    (off_x_km, off_y_km) from the centre, mapped to lon/lat. The radius is
    perturbed by `harmonics` [(freq, amp), ...] with per-blob phases."""
    latr = math.radians(clat)
    km_per_deg_lat = 111.0
    km_per_deg_lon = 111.0 * math.cos(latr)
    rot = math.radians(rot_deg)
    phases = [2.0 * math.pi * _hash01(seed * (freq + 1.7)) for freq, _ in harmonics]
    pts = []
    for i in range(n):
        th = 2.0 * math.pi * i / n
        wobble = 1.0 + sum(amp * math.sin(freq * th + ph) for (freq, amp), ph in zip(harmonics, phases))
        ex, ey = a_km * math.cos(th) * wobble, b_km * math.sin(th) * wobble
        rx = off_x_km + ex * math.cos(rot) - ey * math.sin(rot)
        ry = off_y_km + ex * math.sin(rot) + ey * math.cos(rot)
        pts.append((clon + rx / km_per_deg_lon, clat + ry / km_per_deg_lat))
    return Polygon(pts)


def _lake_shape(clon, clat, a_km, b_km, rot_deg):
    """Build a stylised, natural-looking lake: a heavily-wobbled main body
    unioned with a handful of smaller blobs pinned around its rim, so the
    coastline grows peninsulas and bays instead of reading as an oval. Fully
    deterministic (phases/positions/sizes derive from the centre), so re-bakes
    are reproducible."""
    seed = clon * 12.9898 + clat * 78.233
    rot = math.radians(rot_deg)
    avg = 0.5 * (a_km + b_km)

    body = _blob(
        clon, clat, 0.0, 0.0, a_km, b_km, rot_deg, seed,
        [(2, 0.16), (3, 0.12), (5, 0.08), (7, 0.05), (11, 0.03)], n=72,
    )
    parts = [body]

    n_lobes = 3 + int(_hash01(seed * 1.11) * 4.0)  # 3..6
    for j in range(n_lobes):
        # Spread lobes around the rim with a little jitter.
        ang = 2.0 * math.pi * (j + 0.5 * _hash01(seed + j * 2.3)) / n_lobes
        # Rim direction of the (unrotated) ellipse, rotated into world km.
        ex, ey = a_km * math.cos(ang), b_km * math.sin(ang)
        dx = ex * math.cos(rot) - ey * math.sin(rot)
        dy = ex * math.sin(rot) + ey * math.cos(rot)
        frac = 0.72 + 0.28 * _hash01(seed + j * 3.7)  # sit near/just past the rim
        la = (0.28 + 0.34 * _hash01(seed + j * 5.1)) * avg
        lb = la * (0.55 + 0.35 * _hash01(seed + j * 7.9))
        lrot = 360.0 * _hash01(seed + j * 9.3)
        parts.append(
            _blob(
                clon, clat, dx * frac, dy * frac, la, lb, lrot, seed + j * 13.0,
                [(2, 0.22), (3, 0.14)], n=32,
            )
        )
    return unary_union(parts)


def highland_lakes_geom():
    """Union of the hand-digitised Central Plateau lakes."""
    return unary_union([_lake_shape(*lake[1:]) for lake in HIGHLAND_LAKES])


def _bbox_overlaps(shp_bbox, W, S, E, N):
    if not shp_bbox:
        return False
    xmin, ymin, xmax, ymax = shp_bbox
    return not (xmax < W or xmin > E or ymax < S or ymin > N)


def load_geoms(paths, W, S, E, N):
    """Union of every shapefile geometry whose bbox meets the frame."""
    geoms = []
    for path in paths:
        reader = shapefile.Reader(path)
        for sr in reader.iterShapeRecords():
            if _bbox_overlaps(sr.shape.bbox, W, S, E, N):
                geoms.append(shape(sr.shape.__geo_interface__))
    if not geoms:
        return None
    return unary_union(geoms)


def tile_center(x, y, cols, rows, W, S, E, N):
    """(lon, lat) at the centre of tile (x, y). Row 0 is the northern edge,
    matching the game's `lonlat_of_tile`."""
    lon = W + (E - W) * (x + 0.5) / cols
    lat = N + (S - N) * (y + 0.5) / rows
    return lon, lat


def rasterize_polygons(geom, cols, rows, W, S, E, N):
    """Land/lake fill: a cell is set when its centre falls inside `geom`."""
    grid = bytearray(cols * rows)
    if geom is None:
        return grid
    prepared = prep(geom)
    for y in range(rows):
        for x in range(cols):
            lon, lat = tile_center(x, y, cols, rows, W, S, E, N)
            if prepared.contains(Point(lon, lat)):
                grid[y * cols + x] = 1
    return grid


def _lonlat_to_cell(lon, lat, cols, rows, W, S, E, N):
    fx = (lon - W) / (E - W) * cols - 0.5
    fy = (lat - N) / (S - N) * rows - 0.5
    return fx, fy


def rasterize_lines(geom, cols, rows, W, S, E, N, grid=None):
    """Stroke river centrelines one cell wide. Each segment is supersampled in
    grid space so the marked cells stay 8-connected (no diagonal gaps)."""
    if grid is None:
        grid = bytearray(cols * rows)
    if geom is None:
        return grid

    def mark(fx, fy):
        x, y = round(fx), round(fy)
        if 0 <= x < cols and 0 <= y < rows:
            grid[y * cols + x] = 1

    def stroke(coords):
        cells = [_lonlat_to_cell(lon, lat, cols, rows, W, S, E, N) for lon, lat in coords]
        for (x0, y0), (x1, y1) in zip(cells, cells[1:]):
            steps = max(1, int((abs(x1 - x0) + abs(y1 - y0)) * 2) + 1)
            for i in range(steps + 1):
                t = i / steps
                mark(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)

    def walk(g):
        if g.geom_type == "LineString":
            stroke(list(g.coords))
        elif g.geom_type == "MultiLineString":
            for part in g.geoms:
                stroke(list(part.coords))
        elif g.geom_type == "GeometryCollection":
            for part in g.geoms:
                walk(part)

    walk(geom)
    return grid


def pack_bits(grid, cols, rows, magic):
    """Bit-pack `grid` (row-major, MSB first) behind the shared 8-byte header."""
    out = bytearray(magic)
    out += struct.pack("<HH", cols, rows)
    packed = bytearray((cols * rows + 7) // 8)
    for i, v in enumerate(grid):
        if v:
            packed[i >> 3] |= 1 << (7 - (i & 7))
    out += packed
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--land", required=True, help="ne_10m_land shapefile (no extension)")
    ap.add_argument("--lakes", help="ne_10m_lakes shapefile")
    ap.add_argument("--rivers", action="append", default=[], help="river centreline shapefile (repeatable)")
    ap.add_argument("--out-land", required=True)
    ap.add_argument("--out-water", required=True)
    ap.add_argument("--cols", type=int, required=True)
    ap.add_argument("--rows", type=int, required=True)
    ap.add_argument("--bbox", nargs=4, type=float, required=True, metavar=("W", "S", "E", "N"))
    ap.add_argument(
        "--no-highland-lakes",
        dest="highland_lakes",
        action="store_false",
        help="omit the hand-digitised Central Plateau lakes (Great Lake, ...)",
    )
    args = ap.parse_args()

    W, S, E, N = args.bbox
    cols, rows = args.cols, args.rows

    print(f"Framing {cols}x{rows} over W{W} S{S} E{E} N{N}")

    land = load_geoms([args.land], W, S, E, N)
    land_grid = rasterize_polygons(land, cols, rows, W, S, E, N)
    land_bin = pack_bits(land_grid, cols, rows, b"TASM")
    with open(args.out_land, "wb") as f:
        f.write(land_bin)
    print(f"  land : {sum(land_grid):>7} land cells -> {args.out_land} ({len(land_bin)} B)")

    lakes = load_geoms([args.lakes], W, S, E, N) if args.lakes else None
    if args.highland_lakes:
        hl = highland_lakes_geom()
        lakes = hl if lakes is None else unary_union([lakes, hl])
    rivers = load_geoms(args.rivers, W, S, E, N) if args.rivers else None
    water_grid = rasterize_polygons(lakes, cols, rows, W, S, E, N)
    water_grid = rasterize_lines(rivers, cols, rows, W, S, E, N, grid=water_grid)
    water_bin = pack_bits(water_grid, cols, rows, b"TASW")
    with open(args.out_water, "wb") as f:
        f.write(water_bin)
    print(f"  water: {sum(water_grid):>7} water cells -> {args.out_water} ({len(water_bin)} B)")


if __name__ == "__main__":
    main()
