#!/usr/bin/env python3
"""Assemble OSM coastline ways into land polygons, and report what closes."""
import json
import sys

from shapely.geometry import LineString, Polygon, mapping
from shapely.ops import linemerge, unary_union

src = sys.argv[1]
out = sys.argv[2]

with open(src) as f:
    data = json.load(f)

lines = []
for el in data["elements"]:
    if el.get("type") != "way":
        continue
    g = el.get("geometry")
    if not g or len(g) < 2:
        continue
    lines.append(LineString([(p["lon"], p["lat"]) for p in g]))
print(f"ways: {len(lines)}")

merged = linemerge(unary_union(lines))
parts = list(merged.geoms) if merged.geom_type == "MultiLineString" else [merged]
print(f"merged chains: {len(parts)}")

closed, open_ = [], []
for p in parts:
    # `is_ring` also demands simplicity, and a good many real coastline rings
    # touch themselves at a jetty or a tombolo; closure is the only test that
    # matters here.
    (closed if p.coords[0] == p.coords[-1] else open_).append(p)
print(f"closed rings: {len(closed)}  open chains: {len(open_)}")
for p in open_:
    (x0, y0), (x1, y1) = p.coords[0], p.coords[-1]
    print(f"  open chain {len(p.coords)} pts: {y0:.4f},{x0:.4f} -> {y1:.4f},{x1:.4f}")

land_rings, sea_rings = [], []
for p in closed:
    poly = Polygon(p)
    if not poly.is_valid:
        poly = poly.buffer(0)
    if poly.is_empty:
        continue
    # OSM coastline runs with land on the left, so an island's ring is
    # counter-clockwise (positive signed area) and a ring around enclosed sea
    # is clockwise.
    from shapely.geometry import LinearRing
    if LinearRing(p.coords).is_ccw:
        land_rings.append(poly.buffer(0))
    else:
        sea_rings.append(poly.buffer(0))
print(f"land rings: {len(land_rings)}  sea rings: {len(sea_rings)}")

land = unary_union(land_rings)
if sea_rings:
    land = land.difference(unary_union(sea_rings))

with open(out, "w") as f:
    json.dump({"type": "Feature", "properties": {}, "geometry": mapping(land)}, f)
print(f"wrote {out}; area(deg^2)={land.area:.4f}")
