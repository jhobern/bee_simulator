#!/usr/bin/env python3
"""Fetch Tasmania's real inland water — every river, creek and lake — from
OpenStreetMap and write it as one simplified GeoJSON for `bake_tasmania.py`.

Natural Earth 1:10m only carries the *major* rivers and lakes, which is far too
sparse now that the world grid is fine enough for a hex to be ~170 m: whole
districts ended up more than 25 km from the nearest drop of water, further than
a colony can fly, which is not true of anywhere in Tasmania. OSM has the creeks.

Output data is (C) OpenStreetMap contributors, licensed ODbL
(https://www.openstreetmap.org/copyright). Attribution is required.

The result is tens of megabytes, so unlike `tas_highland_lakes.geojson` it is
*not* committed — the baked masks are the committed artefact. Re-run this only
when re-baking at a new resolution.

Requires: shapely. Example:

    /tmp/tasbake/bin/python tools/fetch_tas_water.py --out tools/data/tas_water.geojson
"""

import argparse
import json
import os
import sys
import time
import urllib.parse
import urllib.request

import shapely
from shapely.geometry import LineString, Polygon, box, mapping, shape
from shapely.ops import linemerge, polygonize, unary_union

# Several public Overpass mirrors, tried in turn: the main endpoint frequently
# times out under load, and rotating is far kinder (and faster) than hammering
# one server with retries.
OVERPASS = [
    "https://overpass.kumi.systems/api/interpreter",
    "https://overpass-api.de/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
]

# Anything narrower than a creek (drains, ditches) is not water a bee can drink
# from reliably, and would smear the map with field drainage.
WATERWAYS = "^(river|stream|canal)$"


def query(s, w, n, e, timeout):
    return f"""[out:json][timeout:{timeout}];
(
  way["waterway"~"{WATERWAYS}"]({s},{w},{n},{e});
  way["natural"="water"]({s},{w},{n},{e});
  relation["natural"="water"]({s},{w},{n},{e});
);
out geom;"""


def fetch(q, rounds=3):
    """POST a query to Overpass, working around a busy server by moving on to
    the next mirror rather than hammering the same one."""
    data = urllib.parse.urlencode({"data": q}).encode()
    for rnd in range(rounds):
        for url in OVERPASS:
            req = urllib.request.Request(
                url,
                data=data,
                # Overpass turns away requests without an identifying agent.
                headers={"User-Agent": "bee_simulator-map-baker/1.0 (OSM water fetch)"},
            )
            try:
                with urllib.request.urlopen(req, timeout=300) as r:
                    return json.loads(r.read())
            except Exception as exc:  # noqa: BLE001 — try the next mirror
                print(f"    {urllib.parse.urlparse(url).netloc} failed ({exc})", flush=True)
        time.sleep(15 * (rnd + 1))
    raise RuntimeError("every Overpass mirror failed")


def rings(lines):
    return list(polygonize(linemerge(lines))) if lines else []


def collect(elements, seen, lines, polys):
    """Turn one tile's Overpass elements into shapely geometry, skipping ways
    already taken from a neighbouring tile (Overpass returns any way that meets
    the box, so borders repeat)."""
    member_way_ids = {
        m["ref"]
        for el in elements
        if el["type"] == "relation"
        for m in el.get("members", [])
        if m["type"] == "way"
    }
    for el in elements:
        key = (el["type"], el["id"])
        if key in seen:
            continue
        seen.add(key)
        if el["type"] == "relation":
            outer, inner = [], []
            for m in el.get("members", []):
                g = m.get("geometry")
                if m["type"] != "way" or not g or len(g) < 2:
                    continue
                line = LineString([(p["lon"], p["lat"]) for p in g])
                (inner if m.get("role") == "inner" else outer).append(line)
            body = rings(outer)
            if not body:
                continue
            merged = unary_union(body)
            holes = rings(inner)
            if holes:
                merged = merged.difference(unary_union(holes))
            if not merged.is_empty:
                polys.append(merged)
            continue
        g = el.get("geometry")
        if not g or len(g) < 2:
            continue
        coords = [(p["lon"], p["lat"]) for p in g]
        tags = el.get("tags", {})
        closed = len(coords) >= 4 and coords[0] == coords[-1]
        if tags.get("natural") == "water" and closed:
            if el["id"] in member_way_ids:
                continue
            p = Polygon(coords)
            if p.is_valid and not p.is_empty:
                polys.append(p)
        elif "waterway" in tags:
            # The tag is kept, not flattened away: `waterway=river` is the
            # trunk network -- the Derwent, the Tamar, the Gordon -- and the
            # bake paints that as open water, while `stream` and `canal` are a
            # metre or two across and become a tile's drinkable flag. Losing
            # this distinction once put the Derwent and Macquarie Harbour on
            # the map as creeks.
            lines.append((tags["waterway"], LineString(coords)))


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", required=True)
    ap.add_argument("--bbox", nargs=4, type=float, default=[143.7, -43.75, 148.5, -39.5],
                    metavar=("W", "S", "E", "N"))
    ap.add_argument("--step", type=float, default=0.5, help="tile size in degrees")
    ap.add_argument("--simplify", type=float, default=0.0005,
                    help="simplification tolerance in degrees (~50 m, well under a hex)")
    ap.add_argument("--min-area", type=float, default=0.01,
                    help="drop water bodies smaller than this many km^2")
    ap.add_argument("--pause", type=float, default=2.0, help="seconds between tiles")
    ap.add_argument("--land", help="ne_10m_land shapefile (no extension); tiles holding no "
                                   "land are skipped, since inland water sits on land")
    args = ap.parse_args()

    w0, s0, e0, n0 = args.bbox
    land = None
    if args.land:
        import shapefile  # pyshp; only needed for the ocean-tile skip

        frame = box(w0, s0, e0, n0)
        parts = [
            shape(sr.shape.__geo_interface__)
            for sr in shapefile.Reader(args.land).iterShapeRecords()
            if sr.shape.bbox
            and not (
                sr.shape.bbox[2] < w0
                or sr.shape.bbox[0] > e0
                or sr.shape.bbox[3] < s0
                or sr.shape.bbox[1] > n0
            )
        ]
        land = unary_union([p.intersection(frame) for p in parts]) if parts else None
        if land is not None:
            shapely.prepare(land)

    seen, lines, polys = set(), [], []
    ny = int((n0 - s0) / args.step + 0.999)
    nx = int((e0 - w0) / args.step + 0.999)
    total = nx * ny
    done = 0
    for iy in range(ny):
        for ix in range(nx):
            s = s0 + iy * args.step
            w = w0 + ix * args.step
            n = min(s + args.step, n0)
            e = min(w + args.step, e0)
            done += 1
            if land is not None and not land.intersects(box(w, s, e, n)):
                print(
                    f"[{done}/{total}] {s:.2f},{w:.2f} .. {n:.2f},{e:.2f} — all sea, skipped",
                    flush=True,
                )
                continue
            print(f"[{done}/{total}] {s:.2f},{w:.2f} .. {n:.2f},{e:.2f}", flush=True)
            res = fetch(query(s, w, n, e, 180))
            els = res.get("elements", [])
            before = len(seen)
            collect(els, seen, lines, polys)
            print(f"    {len(els)} elements, {len(seen) - before} new"
                  f" ({len(lines)} lines, {len(polys)} polys so far)", flush=True)
            time.sleep(args.pause)

    # Simplify to just under grid resolution and drop specks, which keeps the
    # file workable without moving any shoreline the game can resolve.
    def km2(g):
        return g.area * 111.0 * 82.0  # rough deg^2 -> km^2 at ~-42 lat

    polys = [g.buffer(0) for g in polys]
    merged = unary_union(polys) if polys else None
    geoms = []
    if merged is not None and not merged.is_empty:
        parts = list(merged.geoms) if merged.geom_type.startswith("Multi") else [merged]
        geoms = [g.simplify(args.simplify, preserve_topology=True)
                 for g in parts if km2(g) >= args.min_area]
    ways = [(kind, g.simplify(args.simplify, preserve_topology=True)) for kind, g in lines]

    fc = {
        "type": "FeatureCollection",
        "features": [
            {"type": "Feature", "properties": {"kind": "lake"}, "geometry": mapping(g)}
            for g in geoms if not g.is_empty
        ] + [
            {
                "type": "Feature",
                "properties": {"kind": "waterway", "waterway": kind},
                "geometry": mapping(g),
            }
            for kind, g in ways if not g.is_empty
        ],
    }
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w") as f:
        json.dump(fc, f, separators=(",", ":"))
    print(f"{len(geoms)} water bodies ({sum(km2(g) for g in geoms):.0f} km2)"
          f" + {len(ways)} waterways -> {args.out}")
    print("Remember: OSM data is ODbL, (C) OpenStreetMap contributors.")


if __name__ == "__main__":
    sys.exit(main())
