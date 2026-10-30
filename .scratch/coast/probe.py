#!/usr/bin/env python3
"""Rasterise a small box of a land source at fine resolution and report the
water share, so a feature can be checked for presence before anything is built
on the source."""
import json
import sys

import numpy as np
import shapely
from shapely.geometry import shape

BOXES = {
    # name: (W, S, E, N)
    "derwent-bridgewater": (147.17, -42.80, 147.33, -42.70),
    "derwent-hobart": (147.23, -43.00, 147.45, -42.80),
    "macquarie-harbour": (145.18, -42.40, 145.50, -42.08),
    "port-davey": (145.90, -43.42, 146.30, -43.26),
    "bruny-neck": (147.30, -43.30, 147.40, -43.24),
    "tamar": (146.75, -41.30, 147.10, -41.05),
}

CELL_M = 14.0


def grid(geom, W, S, E, N):
    h = int((N - S) * 110574 / CELL_M)
    w = int((E - W) * 83212.6 / CELL_M)
    shapely.prepare(geom)
    lons = W + (E - W) * (np.arange(w) + 0.5) / w
    out = np.zeros((h, w), np.uint8)
    for y in range(h):
        lat = N + (S - N) * (y + 0.5) / h
        out[y] = shapely.contains_xy(geom, lons, np.full(w, lat))
    return out


def main():
    path = sys.argv[1]
    if path.endswith(".geojson") or path.endswith(".json"):
        with open(path) as f:
            gj = json.load(f)
        geom = shape(gj["geometry"] if "geometry" in gj else gj)
    else:
        import shapefile
        from shapely.ops import unary_union

        reader = shapefile.Reader(path)
        parts = []
        for sr in reader.iterShapeRecords():
            b = sr.shape.bbox
            if b and not (b[2] < 143.2 or b[0] > 149.0 or b[3] < -44.2 or b[1] > -39.0):
                parts.append(shape(sr.shape.__geo_interface__))
        geom = unary_union(parts)
    names = sys.argv[2:] or list(BOXES)
    for name in names:
        W, S, E, N = BOXES[name]
        g = grid(geom, W, S, E, N)
        land = int(g.sum())
        total = g.size
        print(
            f"{name:22s} {g.shape[1]}x{g.shape[0]} cells @{CELL_M:.0f} m: "
            f"land {land} ({100 * land / total:.1f}%)  water {100 * (1 - land / total):.1f}%"
        )


if __name__ == "__main__":
    main()
