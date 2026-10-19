#!/usr/bin/env python3
"""Bake the Tasmania land + inland-water masks from Natural Earth vectors.

This is the reproducible offline tool that produces the two static assets the
game embeds with `include_bytes!`:

  * ``src/sim/tasmania_mask.bin.zlib``  -- land / ocean        (magic ``TASM``)
  * ``src/sim/tasmania_water.bin.zlib`` -- inland lakes, areal  (magic ``TASW``)
  * ``src/sim/tasmania_creek.bin.zlib`` -- creeks and rivers    (magic ``TASC``)

The water mask and the creek layer used to be one grid, and that was the
largest single accuracy defect in the map: stroking every OpenStreetMap
waterway one cell wide put 13.2% of the island under open water against a real
2.3%, because a creek a few metres across was being drawn 170 m wide and then
widened again by the runtime sampler. They are now two layers with two jobs.
The water mask is areal only -- lake and estuary polygons -- and becomes
`Terrain::Water`. The creek layer is the stroked centrelines, dilated here
rather than at runtime, and becomes a tile's `drinkable` flag: a bee drinks
from a creek without the creek being a lake.

Both are bit-packed, row-major (bit ``y*cols + x``, MSB first) with a shared
8-byte header: 4 magic bytes + ``u16`` cols + ``u16`` rows (little-endian), and
the whole file (header included) is then zlib-compressed. The masks are mostly
long runs of sea or land, so they shrink 10-65x; the game inflates them only
when it generates this map. The game upsamples them ``TAS_SCALE``x at load, so
re-baking at a higher ``--cols``/``--rows`` is the one-command way to add
coastline/river detail for a bigger playable grid (see design doc 11.5).

Data:
  * ne_10m_land                       -- land polygons (public domain)
  * ne_10m_lakes                      -- lake polygons: Gordon, Pedder (PD)
  * ne_10m_rivers_lake_centerlines    -- major rivers incl. Tamar + Derwent (PD)
  * ne_10m_rivers_australia           -- finer AU rivers: Gordon, Arthur (PD)
  * tools/data/tas_highland_lakes.geojson -- Central Plateau lake outlines
        fetched from OpenStreetMap (ODbL, (C) OpenStreetMap contributors), see
        tools/fetch_highland_lakes.sh. Attribution required.

Requires: pyshp, shapely.

Example (matches the checked-in assets):
  python tools/bake_tasmania.py \
      --land        data/ne_10m_land/ne_10m_land \
      --lakes       data/ne_10m_lakes/ne_10m_lakes \
      --rivers      data/ne_10m_rivers_lake_centerlines/ne_10m_rivers_lake_centerlines \
      --rivers      data/ne_10m_rivers_australia/ne_10m_rivers_australia \
      --out-land    src/sim/tasmania_mask.bin.zlib \
      --out-water   src/sim/tasmania_water.bin.zlib \
      --out-creek   src/sim/tasmania_creek.bin.zlib \
      --osm-water   tools/data/tas_water.geojson \
      --cols 4592 --rows 2720 \
      --bbox 143.7 -43.75 148.5 -39.5
"""

import argparse
import json
import os
import struct
import zlib

import numpy as np
import shapefile  # pyshp
import shapely
from shapely.geometry import shape
from shapely.ops import unary_union


# Tasmania's Central Plateau lake district (Great Lake, Arthurs, St Clair,
# Sorell/Crescent, the Mersey/Forth hydro lakes, Lake Trevallyn, ...) is absent
# from Natural Earth 1:10m -- that source only carries Lake Gordon + Lake Pedder
# in the frame -- which left the highlands with no reachable water for the bees'
# nest cooling. Rather than fake the shorelines procedurally (which always reads
# as smooth "dough"), we bake real vector outlines fetched once from
# OpenStreetMap (ODbL, see tools/fetch_highland_lakes.sh) and simplified to just
# under grid resolution. The committed GeoJSON keeps the bake reproducible and
# offline.
HIGHLAND_LAKES_GEOJSON = os.path.join(os.path.dirname(__file__), "data", "tas_highland_lakes.geojson")


def highland_lakes_geom(path=HIGHLAND_LAKES_GEOJSON):
    """Union of the real Central Plateau lake outlines (OpenStreetMap, ODbL)."""
    with open(path) as f:
        fc = json.load(f)
    geoms = [shape(feat["geometry"]).buffer(0) for feat in fc["features"]]
    return unary_union(geoms) if geoms else None


def osm_water_geoms(path):
    """Split an OpenStreetMap water GeoJSON (see `tools/fetch_tas_water.py`)
    into (lake polygons, waterway centrelines).

    Natural Earth's 1:10m rivers are only the trunk streams, which leaves whole
    districts dry on a grid this fine. This layer is every creek and tarn OSM
    knows, so the map's water is as dense as the real country's."""
    with open(path) as f:
        fc = json.load(f)
    lakes, ways = [], []
    for feat in fc["features"]:
        g = shape(feat["geometry"])
        if feat.get("properties", {}).get("kind") == "waterway":
            ways.append(g)
        else:
            lakes.append(g.buffer(0))
    return (
        unary_union(lakes) if lakes else None,
        unary_union(ways) if ways else None,
    )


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
    """Land/lake fill: a cell is set when its centre falls inside `geom`.

    Tested a row at a time through shapely's vectorised point-in-polygon, which
    matters at bake resolutions of ten million-plus cells — the same job cell by
    cell in Python takes the best part of an hour."""
    grid = bytearray(cols * rows)
    if geom is None:
        return grid
    shapely.prepare(geom)
    lons = W + (E - W) * (np.arange(cols) + 0.5) / cols
    for y in range(rows):
        lat = N + (S - N) * (y + 0.5) / rows
        hit = shapely.contains_xy(geom, lons, np.full(cols, lat))
        if hit.any():
            grid[y * cols : (y + 1) * cols] = hit.astype(np.uint8).tobytes()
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


def dilate(grid, cols, rows):
    """Grow a stroked mask two cells either side in x, in place of the runtime
    footprint scan it replaces.

    Two cells in x and none in y because that is the shape of the thing being
    replaced: a baked cell is 87 x 173 m and a hex is 150 x 173 m, so a hex's
    footprint is about two cells wide and one tall, and the old sampler's union
    was almost entirely horizontal. Measured on the hex grid, this puts 12.72%
    of land within reach of a creek against the old sampler's 13.21% of land
    under water -- and it is the cheapest of the variants tried (142,691 B
    against 155,837 for a 3x3).

    The game used to sample the water mask with `Sample::Any` -- read every
    baked cell a hex covers and take the union -- because a one-cell-wide
    creek vanishes under centre sampling. That scan cost 95 ms of a 305 ms
    world-gen. Dilating here instead recovers the same reach for nothing at
    runtime, and the file gets *smaller*: more cells are set, but they are set
    in longer runs, and zlib would rather have runs."""
    g = np.frombuffer(bytes(grid), dtype=np.uint8).reshape(rows, cols)
    out = g.copy()
    for dx in (-2, -1, 1, 2):
        out |= np.roll(g, dx, axis=1)
    return bytearray(out.tobytes())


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


def write_mask(path, raw):
    """zlib-compress a packed mask (header included) and write it to `path`.

    Returns the compressed size. The game inflates it with flate2's
    `ZlibDecoder` only when it generates this map.
    """
    compressed = zlib.compress(bytes(raw), 9)
    with open(path, "wb") as f:
        f.write(compressed)
    return len(compressed)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--land", required=True, help="ne_10m_land shapefile (no extension)")
    ap.add_argument("--lakes", help="ne_10m_lakes shapefile")
    ap.add_argument("--rivers", action="append", default=[], help="river centreline shapefile (repeatable)")
    ap.add_argument("--out-land", required=True)
    ap.add_argument("--out-water", required=True)
    ap.add_argument("--out-creek", required=True)
    ap.add_argument("--cols", type=int, required=True)
    ap.add_argument("--rows", type=int, required=True)
    ap.add_argument("--bbox", nargs=4, type=float, required=True, metavar=("W", "S", "E", "N"))
    ap.add_argument(
        "--osm-water",
        help="OpenStreetMap water GeoJSON from tools/fetch_tas_water.py "
             "(every creek and tarn; Natural Earth alone is far too sparse)",
    )
    ap.add_argument(
        "--no-highland-lakes",
        dest="highland_lakes",
        action="store_false",
        help="omit the OpenStreetMap Central Plateau lakes (Great Lake, ...)",
    )
    args = ap.parse_args()

    W, S, E, N = args.bbox
    cols, rows = args.cols, args.rows

    print(f"Framing {cols}x{rows} over W{W} S{S} E{E} N{N}")

    land = load_geoms([args.land], W, S, E, N)
    land_grid = rasterize_polygons(land, cols, rows, W, S, E, N)
    land_bin = pack_bits(land_grid, cols, rows, b"TASM")
    land_z = write_mask(args.out_land, land_bin)
    print(
        f"  land : {sum(land_grid):>7} land cells -> {args.out_land} "
        f"({len(land_bin)} B raw, {land_z} B zlib)"
    )

    lakes = load_geoms([args.lakes], W, S, E, N) if args.lakes else None
    if args.highland_lakes:
        hl = highland_lakes_geom()
        lakes = hl if lakes is None else unary_union([lakes, hl])
    rivers = load_geoms(args.rivers, W, S, E, N) if args.rivers else None
    if args.osm_water:
        osm_lakes, osm_ways = osm_water_geoms(args.osm_water)
        if osm_lakes is not None:
            lakes = osm_lakes if lakes is None else unary_union([lakes, osm_lakes])
        if osm_ways is not None:
            rivers = osm_ways if rivers is None else unary_union([rivers, osm_ways])
    water_grid = rasterize_polygons(lakes, cols, rows, W, S, E, N)
    water_bin = pack_bits(water_grid, cols, rows, b"TASW")
    water_z = write_mask(args.out_water, water_bin)
    print(
        f"  water: {sum(water_grid):>7} water cells -> {args.out_water} "
        f"({len(water_bin)} B raw, {water_z} B zlib)"
    )

    creek_grid = dilate(rasterize_lines(rivers, cols, rows, W, S, E, N), cols, rows)
    creek_bin = pack_bits(creek_grid, cols, rows, b"TASC")
    creek_z = write_mask(args.out_creek, creek_bin)
    print(
        f"  creek: {sum(creek_grid):>7} creek cells -> {args.out_creek} "
        f"({len(creek_bin)} B raw, {creek_z} B zlib)"
    )


if __name__ == "__main__":
    main()
