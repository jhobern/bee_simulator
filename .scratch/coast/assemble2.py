#!/usr/bin/env python3
"""Assemble OpenStreetMap coastline ways into land polygons.

OSM maps the sea's edge as directed ways tagged ``natural=coastline``, with
**land on the left**. Chained end to end in their own direction they close into
rings: an island's ring runs counter-clockwise, and a ring drawn round a body of
sea enclosed by land -- which is how OSM maps a large estuary such as the
Derwent above its mouth -- runs clockwise.

That direction is the whole point of this file, and it is why the ways are
chained here by node coordinate rather than handed to shapely's ``linemerge``:
``linemerge`` is free to reverse a line when it joins it to its neighbour, and
it does, which destroys the one signal that says which side is water. Measured:
through ``linemerge`` every one of the 2,962 rings came out counter-clockwise
and the Derwent at Claremont read as land; chained by hand the same data yields
clockwise rings and cuts the estuary out.
"""
import argparse
import json

from shapely.geometry import LinearRing, Polygon, mapping
from shapely.ops import unary_union


def rings_from_ways(ways):
    """Chain directed ways into closed rings, keeping each way's direction."""
    starts = {}
    for w in ways:
        starts.setdefault(w[0], []).append(w)
    rings, leftover = [], []
    used = set()
    for w in ways:
        if id(w) in used:
            continue
        chain = list(w)
        used.add(id(w))
        while chain[0] != chain[-1]:
            nxt = None
            for cand in starts.get(chain[-1], ()):
                if id(cand) not in used:
                    nxt = cand
                    break
            if nxt is None:
                break
            used.add(id(nxt))
            chain.extend(nxt[1:])
        (rings if chain[0] == chain[-1] else leftover).append(chain)
    return rings, leftover


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("src", help="Overpass JSON of natural=coastline ways, out geom")
    ap.add_argument("out", help="GeoJSON to write")
    args = ap.parse_args()

    with open(args.src) as f:
        data = json.load(f)
    ways = [
        [(p["lon"], p["lat"]) for p in el["geometry"]]
        for el in data["elements"]
        if el.get("type") == "way" and len(el.get("geometry") or ()) > 1
    ]
    print(f"ways: {len(ways)}")

    rings, leftover = rings_from_ways(ways)
    print(f"closed rings: {len(rings)}  unclosed chains: {len(leftover)}")
    for chain in leftover:
        print(
            f"  unclosed {len(chain)} pts: "
            f"{chain[0][1]:.4f},{chain[0][0]:.4f} -> {chain[-1][1]:.4f},{chain[-1][0]:.4f}"
        )

    land, sea = [], []
    for chain in rings:
        if len(chain) < 4:
            continue
        ring = LinearRing(chain)
        poly = Polygon(ring)
        if not poly.is_valid:
            poly = poly.buffer(0)
        if poly.is_empty:
            continue
        (land if ring.is_ccw else sea).append(poly)
    print(f"land rings: {len(land)}  enclosed-sea rings: {len(sea)}")
    print(f"sea ring areas (deg^2), largest first: "
          f"{[round(p.area, 5) for p in sorted(sea, key=lambda p: -p.area)[:8]]}")

    geom = unary_union(land)
    if sea:
        geom = geom.difference(unary_union(sea))
    with open(args.out, "w") as f:
        json.dump({"type": "Feature", "properties": {}, "geometry": mapping(geom)}, f)
    print(f"wrote {args.out}; land area {geom.area:.4f} deg^2")


if __name__ == "__main__":
    main()
