#!/usr/bin/env python3
"""Fetch Tasmania's coastline from OpenStreetMap and assemble it into the land
polygon `bake_tasmania.py` cuts the island out of.

Why this exists rather than Natural Earth. The shipped land mask was cut from
`ne_10m_land`, whose 1:10m generalisation stops the Derwent estuary at
**-42.780** — the head of the estuary in that source is level with Dowsing
Point. The real tidal water runs a further 5.6 km north past Berriedale,
Claremont and Austins Ferry to the Bridgewater causeway, and OpenStreetMap's
coastline carries it: transected at 90 m intervals, OSM's sea reaches
**-42.730**. Macquarie Harbour, Port Davey and Bathurst Harbour were measured
on the same transect method and are present in *both* sources, so the Derwent
above Dowsing Point is the one estuary this fetch is here to recover.

It is also four hundred times smaller than the alternative. The assembled
OpenStreetMap land polygons published at osmdata.openstreetmap.de are 880 MiB
(`land-polygons-complete-4326.zip`, measured by `Content-Length`); the
coastline ways inside a box round Tasmania are 26 MB of Overpass JSON. The
simplified variant of the bulk download is 23 MiB but is generalised, and
generalisation is precisely the defect being fixed, so it was not used.

OSM maps the sea's edge as directed ways tagged `natural=coastline`, with land
on the left. Chained end to end *in their own direction* they close into rings:
an island's ring runs counter-clockwise, and a ring drawn round sea that land
encloses runs clockwise, which is how a large body of enclosed salt water would
have to be mapped. So the ways are chained here by node coordinate rather than
handed to shapely's `linemerge`, which is free to reverse a line when it joins
it to a neighbour.

That is a precaution and not a fix, and it is worth saying so rather than
implying it earned its keep: **measured, it changes nothing in this frame.**
Tasmania's 4,190 coastline ways close into 2,962 rings and every one of them is
counter-clockwise, chained either way, so the two assemblies produce
geometrically equal polygons (symmetric difference 0.0 deg^2). Macquarie
Harbour, Port Davey and the Derwent are all concavities of the main ring, not
rings of their own. The hand chaining stays because the next re-fetch may not
be so lucky and the failure would be silent — a harbour quietly filled in.

Output data is (C) OpenStreetMap contributors, licensed ODbL
(https://www.openstreetmap.org/copyright). Attribution is required.

The result is about 11 MB, so like `tas_water.geojson` and unlike
`tas_highland_lakes.geojson` it is **not** committed — the baked land mask is
the committed artefact. Re-run this only when re-baking.

Requires: shapely. Example:

    python tools/fetch_tas_coastline.py --out tools/data/tas_coastline.geojson
"""

import argparse
import json
import time
import urllib.parse
import urllib.request

from shapely.geometry import LinearRing, Polygon, mapping
from shapely.ops import unary_union

# The same mirrors `fetch_tas_water.py` rotates through, for the same reason:
# the main endpoint frequently times out under load.
OVERPASS = [
    "https://overpass-api.de/api/interpreter",
    "https://overpass.kumi.systems/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
]


def query(s, w, n, e, timeout):
    return f"""[out:json][timeout:{timeout}];
way["natural"="coastline"]({s},{w},{n},{e});
out geom;"""


def fetch(q, rounds=3):
    data = urllib.parse.urlencode({"data": q}).encode()
    for rnd in range(rounds):
        for url in OVERPASS:
            req = urllib.request.Request(
                url,
                data=data,
                # Overpass turns away requests without an identifying agent.
                headers={"User-Agent": "bee_simulator-map-baker/1.0 (OSM coastline fetch)"},
            )
            try:
                with urllib.request.urlopen(req, timeout=600) as r:
                    return json.loads(r.read())
            except Exception as exc:  # noqa: BLE001 — try the next mirror
                print(f"    {urllib.parse.urlparse(url).netloc} failed ({exc})", flush=True)
        time.sleep(15 * (rnd + 1))
    raise RuntimeError("every Overpass mirror failed")


def rings_from_ways(ways):
    """Chain directed ways into closed rings, keeping each way's direction.

    Returns `(rings, unclosed)`. A chain that never closes is a coastline that
    leaves the queried box — mainland Australia does this — and is the caller's
    to judge.
    """
    starts = {}
    for w in ways:
        starts.setdefault(w[0], []).append(w)
    rings, unclosed, used = [], [], set()
    for w in ways:
        if id(w) in used:
            continue
        chain, used_now = list(w), {id(w)}
        used.add(id(w))
        while chain[0] != chain[-1]:
            nxt = next((c for c in starts.get(chain[-1], ()) if id(c) not in used), None)
            if nxt is None:
                break
            used.add(id(nxt))
            used_now.add(id(nxt))
            chain.extend(nxt[1:])
        (rings if chain[0] == chain[-1] else unclosed).append(chain)
    return rings, unclosed


def land_polygon(rings):
    """Land as a polygon: the counter-clockwise rings, less the clockwise ones."""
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
    print(f"  {len(land)} island rings, {len(sea)} enclosed-sea rings")
    geom = unary_union(land)
    if sea:
        geom = geom.difference(unary_union(sea))
    return geom


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", required=True)
    # Wider than the game's frame on every side, so that every ring the frame
    # touches closes inside the query rather than being clipped into an open
    # chain that cannot be told land from sea.
    ap.add_argument(
        "--bbox",
        nargs=4,
        type=float,
        default=[143.2, -44.2, 149.0, -39.0],
        metavar=("W", "S", "E", "N"),
    )
    ap.add_argument(
        "--frame-north",
        type=float,
        default=-39.5,
        help="the game's northern edge; an unclosed chain wholly north of it is harmless",
    )
    ap.add_argument("--cache", help="Overpass JSON to read instead of fetching")
    args = ap.parse_args()

    w, s, e, n = args.bbox
    if args.cache:
        with open(args.cache) as f:
            res = json.load(f)
    else:
        print(f"Fetching coastline ways over {s},{w} .. {n},{e}", flush=True)
        res = fetch(query(s, w, n, e, 300))
    ways = [
        [(p["lon"], p["lat"]) for p in el["geometry"]]
        for el in res.get("elements", ())
        if el.get("type") == "way" and len(el.get("geometry") or ()) > 1
    ]
    print(f"  {len(ways)} coastline ways")

    rings, unclosed = rings_from_ways(ways)
    print(f"  {len(rings)} closed rings, {len(unclosed)} unclosed chains")
    for chain in unclosed:
        lats = [p[1] for p in chain]
        inside = min(lats) < args.frame_north
        print(
            f"    unclosed chain, {len(chain)} points, lat {min(lats):.4f}..{max(lats):.4f}"
            + ("  ** INSIDE THE GAME FRAME **" if inside else "  (north of the frame, dropped)")
        )

    geom = land_polygon(rings)
    with open(args.out, "w") as f:
        json.dump({"type": "Feature", "properties": {}, "geometry": mapping(geom)}, f)
    print(f"wrote {args.out}: land area {geom.area:.4f} deg^2")


if __name__ == "__main__":
    main()
