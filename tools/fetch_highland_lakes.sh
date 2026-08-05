#!/usr/bin/env bash
#
# Fetch the real Central Plateau lake outlines from OpenStreetMap and bake them
# into tools/data/tas_highland_lakes.geojson (the committed, offline source used
# by bake_tasmania.py). Natural Earth 1:10m omits these highland lakes, so we use
# OSM for real shorelines instead of faking them procedurally.
#
# Output data is (C) OpenStreetMap contributors, licensed ODbL
# (https://www.openstreetmap.org/copyright). Attribution is required.
#
# Requires: curl, plus a Python with shapely (e.g. the tools venv).
#   PYTHON=/tmp/tasbake/bin/python tools/fetch_highland_lakes.sh
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
PYTHON="${PYTHON:-python3}"
BBOX="${BBOX:--42.4,145.85,-41.35,147.3}"   # S,W,N,E: the Central Plateau
RAW="$HERE/data/tas_highland_water.osm.json"
OUT="$HERE/data/tas_highland_lakes.geojson"
SIMPLIFY_DEG="${SIMPLIFY_DEG:-0.0008}"       # ~65-90 m, well under grid resolution
MIN_AREA_KM2="${MIN_AREA_KM2:-0.05}"         # drop specks < 5 ha

mkdir -p "$HERE/data"

read -r S W N E <<<"$(echo "$BBOX" | tr ',' ' ')"
QUERY="[out:json][timeout:180];
(
  way[\"natural\"=\"water\"]($S,$W,$N,$E);
  relation[\"natural\"=\"water\"]($S,$W,$N,$E);
);
out geom;"

echo "Fetching OSM water for bbox S,W,N,E = $BBOX ..."
for attempt in 1 2 3 4 5; do
  curl -s -m 195 "https://overpass-api.de/api/interpreter" \
    --data-urlencode "data=$QUERY" -o "$RAW" || true
  if head -c 20 "$RAW" | grep -q '{'; then break; fi
  echo "  attempt $attempt failed (server busy); retrying..."; sleep 20
done
head -c 20 "$RAW" | grep -q '{' || { echo "Overpass fetch failed"; exit 1; }

"$PYTHON" - "$RAW" "$OUT" "$SIMPLIFY_DEG" "$MIN_AREA_KM2" <<'PY'
import json, sys
from shapely.geometry import LineString, Polygon, mapping, shape
from shapely.ops import linemerge, polygonize, unary_union

raw, out, tol, min_area = sys.argv[1], sys.argv[2], float(sys.argv[3]), float(sys.argv[4])
els = json.load(open(raw))["elements"]

member_way_ids = {m["ref"] for e in els if e["type"] == "relation"
                  for m in e.get("members", []) if m["type"] == "way"}

def rings(lines):
    return list(polygonize(linemerge(lines))) if lines else []

polys = []
for e in els:                                   # relations: outer minus inner
    if e["type"] != "relation":
        continue
    outer, inner = [], []
    for m in e.get("members", []):
        g = m.get("geometry")
        if m["type"] != "way" or not g or len(g) < 2:
            continue
        line = LineString([(p["lon"], p["lat"]) for p in g])
        (inner if m.get("role") == "inner" else outer).append(line)
    op = rings(outer)
    if not op:
        continue
    body = unary_union(op)
    ip = rings(inner)
    if ip:
        body = body.difference(unary_union(ip))
    if not body.is_empty:
        polys.append(body)

for e in els:                                   # standalone closed ways
    if e["type"] != "way" or e["id"] in member_way_ids:
        continue
    g = e.get("geometry")
    if not g or len(g) < 4:
        continue
    coords = [(p["lon"], p["lat"]) for p in g]
    if coords[0] != coords[-1]:
        continue
    p = Polygon(coords)
    if p.is_valid and not p.is_empty:
        polys.append(p)

merged = unary_union([p.buffer(0) for p in polys])
geoms = list(merged.geoms) if merged.geom_type == "MultiPolygon" else [merged]
km2 = lambda g: g.area * 111.0 * 82.0           # rough deg^2 -> km^2 at ~-42 lat
geoms = [g.simplify(tol, preserve_topology=True) for g in geoms if km2(g) >= min_area]
geoms = [g for g in geoms if not g.is_empty]
geoms.sort(key=km2, reverse=True)

fc = {"type": "FeatureCollection",
      "features": [{"type": "Feature", "properties": {}, "geometry": mapping(g)} for g in geoms]}
json.dump(fc, open(out, "w"), separators=(",", ":"))
print(f"{len(geoms)} water bodies, {sum(km2(g) for g in geoms):.0f} km2 -> {out}")
PY

rm -f "$RAW"
echo "Done. Remember: OSM data is ODbL, (C) OpenStreetMap contributors."
