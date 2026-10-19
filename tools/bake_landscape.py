#!/usr/bin/env python3
"""Bake Tasmania's vegetation, urban and elevation layers from public data.

This is the reproducible offline tool behind three more `include_bytes!`
assets, baked once and committed; the sources it reads are 1.8 GB and are
never committed:

  * ``src/sim/tasmania_veg.bin.zlib``   -- TASVEG 5.0 vegetation group (``TASV``)
  * ``src/sim/tasmania_urban.bin.zlib`` -- TASVEG built-up land        (``TASU``)
  * ``src/sim/tasmania_elev.bin.zlib``  -- Copernicus GLO-90 heights   (``TASE``)

Provenance, stated plainly because both sources have limits a player would
never guess at:

  * **TASVEG 5.0**, Tasmanian Vegetation Monitoring and Mapping Program,
    downloaded from the LIST (www.theLIST.tas.gov.au), CC BY 3.0 AU,
    ``(C) State of Tasmania``. Its own metadata calls the mapping
    *"indicative only and most polygons have not been field verified"* --
    it is a remote-sensed statewide product, not a survey, and a given
    paddock may well be something else. It is still immeasurably better
    than Perlin noise, which is the thing it replaces.
  * **Copernicus DEM GLO-90**, ``(C) DLR e.V. 2010-2014`` and
    ``(C) Airbus Defence and Space GmbH 2014-2018``, provided under COPERNICUS
    by the European Union and ESA. It is a **DSM**: it records the top of
    whatever reflected the radar, so over the 16.6% of the island that is tall
    wet eucalypt it is measuring canopy, not ground, and reads up to a tree
    height high. No DTM at this resolution and licence appears to exist.

Layer geometry, and why:

  * Vegetation and urban are baked at **mask/2x2 = 2296 x 1360** (0.35 x 0.70 km
    cells), rasterised straight to that grid rather than burned fine and voted
    down. Both were measured: an area-dominant vote favours whichever class
    comes in the largest contiguous patches and pushed dry eucalypt from its
    true 22.7% of land hexes to 25.9%, where burning at the target resolution
    -- a cell-centre sample, the same rule the game uses to read it -- lands
    within 0.1 pt of the full-resolution composition on every class. The grid
    keeps roughly 2x4 hexes per source cell, so a 2 km flight radius still sees
    a mosaic rather than a flat wash, and it costs about 240 KiB against the
    full-resolution bake's 806 KiB.
  * Elevation is **hex-native, 2670 x 2720**: one byte per hex of the game's own
    grid, sampled at the hex centre, in 16 m steps. There is no lattice and no
    resampling, so its error is a uniform 4.6 m RMS everywhere rather than 4-5x
    worse in the high-relief country that is two-thirds of Tasmania. It is the
    only option measured that keeps Cataract Gorge (111% of its true 86 m) and
    98% of 400 comparable incised sites statewide; at 1 km the gorge retains
    0-53%. The plane is MED (LOCO-I/JPEG-LS) predicted in 2-D before zlib,
    which beats a row delta by 11.6% and plain zlib by 27.3%: 919,853 B against
    1,264,563 B.

A trap worth a line of its own: agricultural land's mapping code is **FAL** in
TASVEG 5.0, not 4.0's ``FAG``. ``FAL`` alone is 16.76% of the state, so a script
keyed on the old code silently loses a sixth of Tasmania. Nothing here keys on
``VEGCODE`` except the urban layer, but the next person will be tempted.

Requires: numpy, rasterio, pyogrio, geopandas, scipy.

Example (matches the checked-in assets):
  python tools/bake_landscape.py \
      --tasveg  <dir>/TASVEG_5_0.shp \
      --dem     <dir>/dem \
      --mask    src/sim/tasmania_mask.bin.zlib \
      --out-veg   src/sim/tasmania_veg.bin.zlib \
      --out-urban src/sim/tasmania_urban.bin.zlib \
      --out-elev  src/sim/tasmania_elev.bin.zlib

With ``--fetch`` the script downloads both sources into ``--cache`` first:
the TASVEG statewide zip (1.78 GB) from the LIST, and the 24 Copernicus GLO-90
1-degree tiles that cover the frame from the OpenTopography public S3 mirror.
"""

import argparse
import glob
import os
import struct
import subprocess
import sys
import zipfile
import zlib

import numpy as np

# The map frame, identical to tools/bake_tasmania.py and src/sim/tasmania.rs.
TAS_N, TAS_S, TAS_W, TAS_E = -39.5, -43.75, 143.7, 148.5
MASK_COLS, MASK_ROWS = 4592, 2720

# The game's hex grid, from src/sim/tasmania.rs. WORLD_W is derived the same
# way the Rust does: the frame is 399.42 km west-east by 469.94 km north-south,
# and one row of hexes is one world unit tall.
TAS_COLS, TAS_ROWS = 2670, 2720
COL_STEP = 0.866_025_4
WORLD_H = float(TAS_ROWS)
WORLD_W = WORLD_H * ((TAS_E - TAS_W) * 83.2126) / ((TAS_N - TAS_S) * 110.574)

# Vertical quantisation of the elevation layer. 16 m is +-0.052 C at the lapse
# rate -- nothing — and it is the step that fits Tasmania's 1,599 m into a byte
# with room to spare. Its real cost is shading: it puts 41-44% of adjacent hex
# pairs in the same bucket.
ELEV_STEP_M = 16

# VEG_GRP_CODE as the TASVEG 5.0 metadata statement numbers them (p.9). The
# strings are taken from the data, which differs from the PDF in two places:
# the data has "Non eucalypt forest and woodland" unhyphenated and "Modified
# land" with a lower-case l. 0 is reserved for "not mapped".
VEG_GROUPS = {
    "Dry eucalypt forest and woodland": 1,
    "Wet eucalypt forest and woodland": 2,
    "Rainforest and related scrub": 3,
    "Non eucalypt forest and woodland": 4,
    "Saltmarsh and wetland": 5,
    "Scrub, heathland and coastal complexes": 6,
    "Highland treeless vegetation": 7,
    "Moorland, sedgeland and rushland": 8,
    "Native grassland": 9,
    "Modified land": 10,
    "Other natural environments": 11,
}

# Built-up land, as TASVEG maps it: FUM "urban" is the built core, FUR
# "urban/residential" the surrounding houses and gardens. Together 729 km^2 =
# 1.06% of the state. The game's third urban step, Fringe, is not a TASVEG
# class and stays derived at runtime.
URBAN_CODES = {"FUR": 1, "FUM": 2}

TASVEG_URL = (
    "https://listdata.thelist.tas.gov.au/opendata/data/LIST_TASVEG_50_STATEWIDE.zip"
)
# Copernicus GLO-90 is distributed per 1-degree tile; OpenTopography mirrors the
# same files over plain HTTPS, which is the only reason this is a one-liner.
DEM_URL = (
    "https://opentopography.s3.sdsc.edu/raster/COP90/COP90_hh/"
    "Copernicus_DSM_COG_30_{ns}{lat:02d}_00_{ew}{lon:03d}_00_DEM.tif"
)


def load_land_mask(path):
    """The game's own baked land/sea mask, as a bool array [rows, cols]."""
    raw = zlib.decompress(open(path, "rb").read())
    assert raw[:4] == b"TASM", raw[:4]
    cols, rows = struct.unpack("<HH", raw[4:8])
    bits = np.unpackbits(np.frombuffer(raw[8:], dtype=np.uint8))[: cols * rows]
    return bits.reshape(rows, cols).astype(bool)


def fetch(cache):
    """Download the two sources into `cache` if they are not already there."""
    os.makedirs(cache, exist_ok=True)
    zip_path = os.path.join(cache, "LIST_TASVEG_50_STATEWIDE.zip")
    if not os.path.exists(zip_path):
        print(f"fetching TASVEG 5.0 (1.78 GB) -> {zip_path}")
        subprocess.run(["curl", "-fL", "-o", zip_path, TASVEG_URL], check=True)
    shp = os.path.join(cache, "LIST_TASVEG_50_STATEWIDE", "TASVEG_5_0.shp")
    if not os.path.exists(shp):
        print("extracting")
        with zipfile.ZipFile(zip_path) as z:
            z.extractall(cache)
    dem = os.path.join(cache, "dem")
    os.makedirs(dem, exist_ok=True)
    for lat in range(int(-TAS_N) - 1, int(-TAS_S) + 1):
        for lon in range(int(TAS_W), int(TAS_E) + 1):
            url = DEM_URL.format(ns="S", lat=lat, ew="E", lon=lon)
            out = os.path.join(dem, os.path.basename(url))
            if os.path.exists(out):
                continue
            # Copernicus publishes land tiles only; a sea-only degree square
            # simply is not there, and that is not an error.
            subprocess.run(["curl", "-fsSL", "-o", out, url], check=False)
            if os.path.exists(out) and os.path.getsize(out) < 1024:
                os.remove(out)
    return shp, dem


def burn(shp, cols, rows):
    """Rasterise TASVEG's vegetation group and urban codes onto a lon/lat grid."""
    import geopandas as gpd
    from rasterio.features import rasterize
    from rasterio.transform import from_bounds

    gdf = gpd.read_file(shp, engine="pyogrio", columns=["VEG_GROUP", "VEGCODE"])
    gdf = gdf.to_crs("EPSG:4326")
    gdf["grp"] = gdf["VEG_GROUP"].map(VEG_GROUPS).fillna(0).astype(np.uint8)
    missing = sorted(set(gdf.loc[gdf["grp"] == 0, "VEG_GROUP"].dropna().unique()))
    if missing:
        raise SystemExit(f"unmapped VEG_GROUP values: {missing}")
    gdf["urb"] = gdf["VEGCODE"].map(URBAN_CODES).fillna(0).astype(np.uint8)
    tr = from_bounds(TAS_W, TAS_S, TAS_E, TAS_N, cols, rows)
    out = []
    for col in ("grp", "urb"):
        sel = gdf[gdf[col] > 0]
        out.append(
            rasterize(
                zip(sel.geometry, sel[col]),
                out_shape=(rows, cols),
                transform=tr,
                fill=0,
                dtype="uint8",
                all_touched=False,
            )
        )
    return out[0], out[1]


def fill_holes(grid, land):
    """Give every land cell a vegetation class by nearest-neighbour fill.

    1.32% of the land under the game's Natural Earth coastline has no TASVEG
    polygon over it -- offshore islands and coastal slivers where the two
    coastlines disagree. Filling them here rather than at runtime lets
    `VegClass` be a total function with no fallback branch in world-gen."""
    from scipy import ndimage

    holes = land & (grid == 0)
    if not holes.any():
        return grid, 0
    _, (iy, ix) = ndimage.distance_transform_edt(
        grid == 0, return_distances=True, return_indices=True
    )
    out = grid.copy()
    out[holes] = grid[iy[holes], ix[holes]]
    return out, int(holes.sum())


def sample_dem(dem_dir, lons, lats):
    """Nearest-neighbour sample of the GLO-90 mosaic onto a lon/lat mesh.

    NaN where no tile covers the point: Copernicus publishes land tiles only,
    so the open sea simply has no data and reads as zero metres."""
    import rasterio

    out = np.full((len(lats), len(lons)), np.nan, dtype=np.float32)
    for path in sorted(glob.glob(os.path.join(dem_dir, "*.tif"))):
        with rasterio.open(path) as src:
            w, s, e, n = src.bounds
            data = src.read(1)
            cx = np.where((lons >= w) & (lons < e))[0]
            cy = np.where((lats > s) & (lats <= n))[0]
            if cx.size == 0 or cy.size == 0:
                continue
            px = ((lons[cx] - w) / (e - w) * src.width).astype(int).clip(0, src.width - 1)
            py = ((n - lats[cy]) / (n - s) * src.height).astype(int).clip(0, src.height - 1)
            out[np.ix_(cy, cx)] = data[np.ix_(py, px)]
    return out


def hex_elevation(dem_dir):
    """True DEM metres at the centre of every hex of the game's grid.

    Odd columns sit half a row lower, so each parity is its own separable
    lon/lat mesh and the whole plane is two vectorised gathers."""
    xs = np.arange(TAS_COLS)
    lon = TAS_W + (xs * COL_STEP) / WORLD_W * (TAS_E - TAS_W)
    ys = np.arange(TAS_ROWS, dtype=np.float64)
    lat_even = TAS_N + ys / WORLD_H * (TAS_S - TAS_N)
    lat_odd = TAS_N + (ys + 0.5) / WORLD_H * (TAS_S - TAS_N)
    ev, od = np.arange(0, TAS_COLS, 2), np.arange(1, TAS_COLS, 2)
    out = np.empty((TAS_ROWS, TAS_COLS), dtype=np.float32)
    out[:, ev] = sample_dem(dem_dir, lon[ev], lat_even)
    out[:, od] = sample_dem(dem_dir, lon[od], lat_odd)
    np.nan_to_num(out, copy=False, nan=0.0)
    return np.clip(out, 0.0, None)


def med_2d(q):
    """MED (LOCO-I / JPEG-LS) prediction, the residual taken mod 256.

    Each byte is predicted from its left, upper and upper-left neighbours,
    which on a height field beats a row delta by 11.6% and plain zlib by 27.3%.
    The predictor is row-sequential by construction, which is what lets the
    game decode the plane a band at a time instead of holding 7.26 MB of it."""
    a = q.astype(np.int16)
    left = np.zeros_like(a)
    left[:, 1:] = a[:, :-1]
    up = np.zeros_like(a)
    up[1:] = a[:-1]
    ul = np.zeros_like(a)
    ul[1:, 1:] = a[:-1, :-1]
    mx, mn = np.maximum(left, up), np.minimum(left, up)
    med = np.where(ul >= mx, mn, np.where(ul <= mn, mx, left + up - ul))
    return ((a - med) & 0xFF).astype(np.uint8)


def write(path, raw):
    blob = zlib.compress(bytes(raw), 9)
    with open(path, "wb") as f:
        f.write(blob)
    return len(blob)


def main():
    ap = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    ap.add_argument("--tasveg", help="TASVEG_5_0.shp")
    ap.add_argument("--dem", help="directory of Copernicus GLO-90 GeoTIFFs")
    ap.add_argument("--cache", default="tools/data/landscape", help="--fetch download dir")
    ap.add_argument("--fetch", action="store_true", help="download the sources first")
    ap.add_argument("--mask", default="src/sim/tasmania_mask.bin.zlib")
    ap.add_argument("--out-veg", default="src/sim/tasmania_veg.bin.zlib")
    ap.add_argument("--out-urban", default="src/sim/tasmania_urban.bin.zlib")
    ap.add_argument("--out-elev", default="src/sim/tasmania_elev.bin.zlib")
    args = ap.parse_args()

    shp, dem_dir = args.tasveg, args.dem
    if args.fetch:
        shp, dem_dir = fetch(args.cache)
    if not shp or not dem_dir:
        sys.exit("need --tasveg and --dem, or --fetch")

    land = load_land_mask(args.mask)
    # A cell of the halved grid is land if any of its four source cells is, so
    # the fill below reaches every hex the game can stand on.
    land2 = (
        land[0::2, 0::2] | land[0::2, 1::2] | land[1::2, 0::2] | land[1::2, 1::2]
    )
    cols, rows = MASK_COLS // 2, MASK_ROWS // 2

    print(f"burning TASVEG at {cols}x{rows}")
    veg, urban = burn(shp, cols, rows)
    veg, filled = fill_holes(veg, land2)
    assert not (land2 & (veg == 0)).any(), "a land cell has no vegetation class"
    n = write(args.out_veg, b"TASV" + struct.pack("<HH", cols, rows) + veg.tobytes())
    print(f"  veg  : {cols}x{rows}, {filled:,} land cells filled -> {n:,} B zlib")

    n = write(args.out_urban, b"TASU" + struct.pack("<HH", cols, rows) + urban.tobytes())
    share = 100 * (land2 & (urban > 0)).sum() / land2.sum()
    print(f"  urban: {cols}x{rows}, {share:.2f}% of land cells -> {n:,} B zlib")

    print(f"sampling GLO-90 at {TAS_COLS}x{TAS_ROWS} hex centres")
    elev = hex_elevation(dem_dir)
    q = np.clip(np.round(elev / ELEV_STEP_M), 0, 255).astype(np.uint8)
    head = b"TASE" + struct.pack("<HHH", TAS_COLS, TAS_ROWS, ELEV_STEP_M)
    n = write(args.out_elev, head + med_2d(q).tobytes())
    print(
        f"  elev : {TAS_COLS}x{TAS_ROWS}, max {elev.max():.0f} m "
        f"({int(q.max()) * ELEV_STEP_M} m quantised) -> {n:,} B zlib"
    )


if __name__ == "__main__":
    main()
