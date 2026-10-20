#!/usr/bin/env python3
"""Bake the Tasmania land + inland-water masks from Natural Earth vectors.

This is the reproducible offline tool that produces the two static assets the
game embeds with `include_bytes!`:

  * ``src/sim/tasmania_mask.bin.zlib``  -- land / ocean        (magic ``TASM``)
  * ``src/sim/tasmania_water.bin.zlib`` -- inland lakes, areal  (magic ``TASW``)
  * ``src/sim/tasmania_creek.bin.zlib`` -- creeks, drinkable only (``TASC``)

The water mask and the creek layer used to be one grid, and that was the
largest single accuracy defect in the map: stroking every OpenStreetMap
waterway one cell wide put 13.2% of the island under open water against a real
2.3%, because a creek a few metres across was being drawn 170 m wide and then
widened again by the runtime sampler. They are now two layers with two jobs.

The split is by *geometry*, and it has to be: what becomes `Terrain::Water` is
areal only -- the lake and estuary polygons plus TASVEG's own ``OAQ``
("Water, sea") polygons -- while every line, trunk river and farm drain alike,
becomes a tile's `drinkable` flag. A bee drinks from a river without the river
being a lake; she does not wade the Derwent.

An earlier revision of this split kept the trunk-river centrelines in the water
mask, on the argument that Tasmania's three largest bodies of open water after
the lakes are tidal estuaries -- the Tamar, the Derwent below Bridgewater and
Macquarie Harbour -- that Natural Earth's 1:10m coastline is too coarse to cut
out of the land, and that only the centrelines carry all three. Measured on the
hex grid, that argument does not survive contact with the data. Of those three
the shipped mask delivers only the Tamar, and ``OAQ`` already carries the Tamar
on its own; the Derwent at Bridgewater read as dry land either way. (That note
also said the Derwent at Hobart and Macquarie Harbour were dry land. They were
not, and the correction is two paragraphs down.) So the lines bought one
estuary that was already
there, and charged 4.2 percentage points for it: inland water measured 7.35% of
land tiles with them and 3.17% without, against a true figure of 2.26%
confirmed three independent ways. The lines are stroked one cell wide and then
dilated two cells either side to survive the game's centre sampling, which
draws every river in the state 435 m across, and OpenStreetMap tags a great
many modest Tasmanian rivers ``waterway=river``.

The estuaries are a land-mask problem and are not fixed by painting rivers
wider. They are now fixed by the land mask, and the fix is smaller than the
note above assumed. Re-measured against the built map before anything changed:
Macquarie Harbour, Port Davey and Bathurst Harbour were **already** open water
on every hex of a seven-by-seven window, and so was the Derwent at the Tasman
Bridge. Natural Earth carries all of those. What it does not carry is the
Derwent *above* Dowsing Point: transected at 90 m intervals its estuary ends at
-42.780, where OpenStreetMap's coastline runs a further 5.6 km north to -42.730
at the Bridgewater causeway. So one estuary reach was missing, not three
estuaries, and `--coastline` recovers it.

Both are bit-packed, row-major (bit ``y*cols + x``, MSB first) with a shared
8-byte header: 4 magic bytes + ``u16`` cols + ``u16`` rows (little-endian), and
the whole file (header included) is then zlib-compressed. The masks are mostly
long runs of sea or land, so they shrink 10-65x; the game inflates them only
when it generates this map. The game upsamples them ``TAS_SCALE``x at load, so
re-baking at a higher ``--cols``/``--rows`` is the one-command way to add
coastline/river detail for a bigger playable grid (see design doc 11.5).

Data:
  * tools/data/tas_coastline.geojson  -- land polygons assembled from the
        OpenStreetMap coastline by tools/fetch_tas_coastline.py (ODbL,
        (C) OpenStreetMap contributors). Attribution required.
  * ne_10m_land                       -- the coarse fallback (public domain)
  * ne_10m_lakes                      -- lake polygons: Gordon, Pedder (PD)
  * ne_10m_rivers_lake_centerlines    -- major rivers incl. Tamar + Derwent (PD)
  * ne_10m_rivers_australia           -- finer AU rivers: Gordon, Arthur (PD)
  * TASVEG 5.0 ``OAQ`` polygons             -- "Water, sea": the Tamar, the
        lagoons and the tarns TASVEG maps and Natural Earth does not.
        (C) State of Tasmania, CC BY, from www.theLIST.tas.gov.au
  * tools/data/tas_highland_lakes.geojson -- Central Plateau lake outlines
        fetched from OpenStreetMap (ODbL, (C) OpenStreetMap contributors), see
        tools/fetch_highland_lakes.sh. Attribution required.

Requires: pyshp, shapely.

Example (matches the checked-in assets):
  python tools/bake_tasmania.py \
      --coastline   tools/data/tas_coastline.geojson \
      --lakes       data/ne_10m_lakes/ne_10m_lakes \
      --rivers      data/ne_10m_rivers_lake_centerlines/ne_10m_rivers_lake_centerlines \
      --rivers      data/ne_10m_rivers_australia/ne_10m_rivers_australia \
      --out-land    src/sim/tasmania_mask.bin.zlib \
      --out-water   src/sim/tasmania_water.bin.zlib \
      --out-creek   src/sim/tasmania_creek.bin.zlib \
      --osm-water   tools/data/tas_water.geojson \
      --tasveg      data/LIST_TASVEG_50_STATEWIDE/TASVEG_5_0.shp \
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
    into (lake polygons, trunk rivers, creeks).

    Natural Earth's 1:10m rivers are only the trunk streams, which leaves whole
    districts dry on a grid this fine. This layer is every creek and tarn OSM
    knows, so the map's water is as dense as the real country's.

    The ``waterway`` tag decides which of the two line layers a way joins.
    ``river`` is the trunk network, ``stream`` and ``canal`` are a metre or two
    across; both now end up in the creek layer, but the distinction is kept
    because the two are stroked from different sources and a future revision
    that finds a real areal source for the trunk rivers will want them apart
    again. It is also what tells the fetch which ways to keep at all: when the
    tag was not carried through, the Derwent above Bridgewater was lost."""
    with open(path) as f:
        fc = json.load(f)
    lakes, rivers, creeks = [], [], []
    for feat in fc["features"]:
        props = feat.get("properties", {})
        g = shape(feat["geometry"])
        if props.get("kind") != "waterway":
            lakes.append(g.buffer(0))
        elif props.get("waterway") == "river":
            rivers.append(g)
        else:
            creeks.append(g)
    return (
        unary_union(lakes) if lakes else None,
        unary_union(rivers) if rivers else None,
        unary_union(creeks) if creeks else None,
    )


def tasveg_sea_grid(shp, cols, rows, W, S, E, N):
    """TASVEG's ``OAQ`` ("Water, sea") polygons, rasterised onto the mask grid.

    TASVEG is mapped in MGA zone 55 and is far and away the sharpest water
    outline available for the island -- it is the one source that puts the
    Tamar's actual channel on the map rather than a 1:10m centreline. It stops
    at TASVEG's mapped extent, though, which is why the trunk-river strokes are
    still needed for the Derwent and Macquarie Harbour."""
    import geopandas as gpd
    from rasterio.features import rasterize
    from rasterio.transform import from_bounds

    gdf = gpd.read_file(shp, engine="pyogrio", columns=["VEGCODE"])
    gdf = gdf[gdf["VEGCODE"] == "OAQ"].to_crs("EPSG:4326")
    tr = from_bounds(W, S, E, N, cols, rows)
    g = rasterize(
        ((geom, 1) for geom in gdf.geometry),
        out_shape=(rows, cols),
        transform=tr,
        fill=0,
        dtype="uint8",
    )
    return bytearray(g.reshape(-1))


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


# The Neck: the sand spit that joins North and South Bruny Island, as a line
# of (lat, lon) waypoints down its centre.
#
# These are measured, not eyeballed. TASVEG 5.0's polygons were rasterised at
# 14 m x 9 m over a box round Bruny and the spit read off a row at a time: it
# runs unbroken from -43.2575 to -43.2909, between 83 m and 450 m wide, at its
# narrowest a little north of the Truganini lookout. Each waypoint below is the
# midpoint of TASVEG's land run on that line of latitude. The two end points
# are pulled a short way into the neighbouring landmass -- Natural Earth's
# shoreline sits up to 600 m west of TASVEG's on South Bruny -- so the bridge
# lands on ground the mask already holds rather than stopping just short of it.
THE_NECK = [
    (-43.2555, 147.3630),
    (-43.2575, 147.36215),
    (-43.2625, 147.3567),
    (-43.2675, 147.35115),
    (-43.2725, 147.3458),
    (-43.2775, 147.34075),
    (-43.2825, 147.33625),
    (-43.2875, 147.33125),
    (-43.2909, 147.3275),
    (-43.2920, 147.3190),
]

# Half the width the corridor is drawn, in metres.
#
# TASVEG's rows put the spit's true width between 73 m and 832 m, median
# 177 m and mean 252 m, over the 401 fine rows that cover it -- so one hex
# (170 m) is very nearly the median, and that is the width this started at.
# It does not survive the hex grid. Hex centres are 147 m apart across the
# columns and alternate columns are offset half a row, so a corridor that
# runs diagonally -- as The Neck does, dropping 4.7 km south while sliding
# 3.7 km west -- can put each row's one hex diagonally across a stagger from
# the next and leave the chain unconnected. Measured on the generated grid,
# 170 m, 200 m and 220 m all still come apart; 252 m joins. That is the
# spit's own measured mean width, so the figure is the honest one and not a
# safety margin: roughly a hex and a half, where the ground is roughly a hex
# and a half.
NECK_HALF_WIDTH_M = 126.0


def bridge_the_neck(grid, cols, rows, W, S, E, N):
    """Join North and South Bruny over The Neck, as a deliberate special case.

    Flood-filled inside a box round Bruny, the shipped mask comes apart into
    two islands: South Bruny at 18,523 cells and North Bruny at 7,042, whose
    closest approach measures 4.04 km -- about 23 hexes of open water where
    there is a road. The owner asked for this one fixed because "Bruny island
    is famous and noticeable", and asked equally clearly that no general rule
    be built: this is a hand-placed special case for a single named landmark
    and it is *not* a precedent for hand-editing coastline anywhere else.

    The cause is worth recording, because it is not the one you would guess
    and not the one this job was briefed with. A mask cell here is 87 m east
    to west by 173 m north to south, and the spit is 100-300 m wide over
    about 5 km, so losing it to the rasteriser was the obvious explanation.
    It is not what happened. Rasterising the Natural Earth land polygons
    themselves at 14 m -- twenty times finer than the bake -- still breaks
    Bruny into two pieces, with the spit missing south of -43.2575. TASVEG's
    polygons over the same box, at the same 14 m, carry it whole. So the
    coastline source simply does not have The Neck; its 1:10m generalisation
    dropped it long before any cell grid was involved. No change of bake
    resolution would bring it back.

    The corridor is drawn as every cell whose centre lies within
    `NECK_HALF_WIDTH_M` of the polyline, measured on the ground rather than in
    degrees. That is one hex across, which is honestly what The Neck is at
    this scale. Nothing is done about the vegetation: these cells are land in
    the land mask and take whatever class the landcover bake gives them. It
    comes to 86 mask cells, 49 hexes on the game grid, and they read
    WetEucalypt 13, Scrub 11, OtherNatural 3, Wetland 1, Modified 1 and
    Unmapped 20. The Unmapped fifth is the landcover bake having no TASVEG
    polygon over ground the coastline said was sea; those hexes fall back to
    grass, and nothing is forced by hand to cover it up.
    """
    km_per_deg_lat = 110.574
    km_per_deg_lon = 83.2126
    before = sum(grid)
    # Work only inside a window round the polyline, with a generous margin.
    lats = [p[0] for p in THE_NECK]
    lons = [p[1] for p in THE_NECK]
    margin = 0.01
    x0 = max(0, int((min(lons) - margin - W) / (E - W) * cols))
    x1 = min(cols, int((max(lons) + margin - W) / (E - W) * cols) + 1)
    y0 = max(0, int((max(lats) + margin - N) / (S - N) * rows))
    y1 = min(rows, int((min(lats) - margin - N) / (S - N) * rows) + 1)

    segs = []
    for (alat, alon), (blat, blon) in zip(THE_NECK, THE_NECK[1:]):
        ax, ay = alon * km_per_deg_lon, alat * km_per_deg_lat
        bx, by = blon * km_per_deg_lon, blat * km_per_deg_lat
        segs.append((ax, ay, bx - ax, by - ay))

    half_km = NECK_HALF_WIDTH_M / 1000.0
    added = 0
    for y in range(y0, y1):
        lat = N + (S - N) * (y + 0.5) / rows
        py = lat * km_per_deg_lat
        for x in range(x0, x1):
            lon = W + (E - W) * (x + 0.5) / cols
            px = lon * km_per_deg_lon
            near = False
            for ax, ay, dx, dy in segs:
                t = ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)
                t = min(1.0, max(0.0, t))
                ex, ey = px - (ax + t * dx), py - (ay + t * dy)
                if ex * ex + ey * ey <= half_km * half_km:
                    near = True
                    break
            if near and not grid[y * cols + x]:
                grid[y * cols + x] = 1
                added += 1
    print(f"  neck : +{added} cells bridging Bruny ({before} -> {sum(grid)} land)")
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


def union(a, b):
    return bytearray(np.frombuffer(bytes(a), np.uint8) | np.frombuffer(bytes(b), np.uint8))


def difference(a, b):
    """`a` minus `b`, cell by cell."""
    return bytearray(
        np.frombuffer(bytes(a), np.uint8) & ~np.frombuffer(bytes(b), np.uint8)
    )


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
    ap.add_argument(
        "--coastline",
        help="land polygon GeoJSON from tools/fetch_tas_coastline.py (OpenStreetMap). "
             "Preferred over --land: Natural Earth stops the Derwent estuary 5.6 km "
             "short of the Bridgewater causeway and this does not.",
    )
    ap.add_argument("--land", help="ne_10m_land shapefile (no extension); the coarse fallback")
    ap.add_argument("--lakes", help="ne_10m_lakes shapefile")
    ap.add_argument("--rivers", action="append", default=[], help="river centreline shapefile (repeatable)")
    ap.add_argument("--out-land", required=True)
    # The water and creek layers are independent of the coastline -- they are
    # cut from TASVEG, Natural Earth and OpenStreetMap water geometry, none of
    # which the land source touches -- so re-cutting the coastline alone is a
    # legitimate run, and demanding the 1.78 GB TASVEG shapefile to do it would
    # not be. Omit either output and that layer is simply not rewritten.
    ap.add_argument("--out-water")
    ap.add_argument("--out-creek")
    ap.add_argument("--cols", type=int, required=True)
    ap.add_argument("--rows", type=int, required=True)
    ap.add_argument("--bbox", nargs=4, type=float, required=True, metavar=("W", "S", "E", "N"))
    ap.add_argument(
        "--osm-water",
        help="OpenStreetMap water GeoJSON from tools/fetch_tas_water.py "
             "(every creek and tarn; Natural Earth alone is far too sparse)",
    )
    ap.add_argument(
        "--tasveg",
        help="TASVEG 5.0 shapefile; its OAQ (\"Water, sea\") polygons join the "
             "water mask (needs geopandas + rasterio)",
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

    if args.coastline:
        with open(args.coastline) as f:
            gj = json.load(f)
        land = shape(gj["geometry"] if "geometry" in gj else gj)
    elif args.land:
        land = load_geoms([args.land], W, S, E, N)
    else:
        ap.error("one of --coastline or --land is required")
    land_grid = rasterize_polygons(land, cols, rows, W, S, E, N)
    land_grid = bridge_the_neck(land_grid, cols, rows, W, S, E, N)
    land_bin = pack_bits(land_grid, cols, rows, b"TASM")
    land_z = write_mask(args.out_land, land_bin)
    print(
        f"  land : {sum(land_grid):>7} land cells -> {args.out_land} "
        f"({len(land_bin)} B raw, {land_z} B zlib)"
    )

    if not (args.out_water or args.out_creek):
        return

    lakes = load_geoms([args.lakes], W, S, E, N) if args.lakes else None
    if args.highland_lakes:
        hl = highland_lakes_geom()
        lakes = hl if lakes is None else unary_union([lakes, hl])
    trunks = load_geoms(args.rivers, W, S, E, N) if args.rivers else None
    creeks = None
    if args.osm_water:
        osm_lakes, osm_rivers, osm_creeks = osm_water_geoms(args.osm_water)
        if osm_lakes is not None:
            lakes = osm_lakes if lakes is None else unary_union([lakes, osm_lakes])
        if osm_rivers is not None:
            trunks = osm_rivers if trunks is None else unary_union([trunks, osm_rivers])
        creeks = osm_creeks
    water_grid = rasterize_polygons(lakes, cols, rows, W, S, E, N)
    if args.tasveg:
        sea = tasveg_sea_grid(args.tasveg, cols, rows, W, S, E, N)
        water_grid = union(water_grid, sea)
        print(f"  tasveg: {sum(sea):>7} OAQ cells folded into the water mask")
    if trunks is not None:
        # The trunk rivers are lines, so by the rule above they water a tile
        # without flooding it. Unioned with the creeks before stroking so the
        # overlap is paid for once.
        creeks = trunks if creeks is None else unary_union([creeks, trunks])
    if args.out_water:
        water_bin = pack_bits(water_grid, cols, rows, b"TASW")
        water_z = write_mask(args.out_water, water_bin)
        print(
            f"  water: {sum(water_grid):>7} water cells -> {args.out_water} "
            f"({len(water_bin)} B raw, {water_z} B zlib)"
        )

    if not args.out_creek:
        return

    creek_grid = dilate(rasterize_lines(creeks, cols, rows, W, S, E, N), cols, rows)
    # A creek that has already been painted as open water is not also a creek;
    # dropping the overlap keeps `drinkable` meaning "water without a lake" and
    # costs the creek layer nothing it had any use for.
    creek_grid = difference(creek_grid, water_grid)
    creek_bin = pack_bits(creek_grid, cols, rows, b"TASC")
    creek_z = write_mask(args.out_creek, creek_bin)
    print(
        f"  creek: {sum(creek_grid):>7} creek cells -> {args.out_creek} "
        f"({len(creek_bin)} B raw, {creek_z} B zlib)"
    )


if __name__ == "__main__":
    main()
