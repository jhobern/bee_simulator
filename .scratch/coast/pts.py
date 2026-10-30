import json, sys
import shapely
from shapely.geometry import shape, Point
from shapely.ops import unary_union

PTS = {
 "Derwent @ Bridgewater":   (-42.7450, 147.2470),
 "Derwent @ Hobart (mid)":  (-42.8850, 147.3480),
 "Derwent @ Taroona":       (-42.9450, 147.3600),
 "Macquarie Hbr centre":    (-42.2500, 145.3500),
 "Macquarie Hbr @ Strahan": (-42.1700, 145.3400),
 "Port Davey entrance":     (-43.3500, 145.9700),
 "Bathurst Harbour":        (-43.3350, 146.1300),
 "Tamar @ Launceston":      (-41.4100, 146.9900),
 "Hobart CBD (land)":       (-42.8820, 147.3270),
 "Launceston CBD (land)":   (-41.4390, 147.1360),
 "Bass Strait (sea)":       (-40.0000, 145.5000),
 "Central Plateau (land)":  (-41.9000, 146.6000),
}
def load(path):
    if path.endswith((".geojson",".json")):
        gj=json.load(open(path)); return shape(gj.get("geometry",gj))
    import shapefile
    rs=shapefile.Reader(path); parts=[]
    for sr in rs.iterShapeRecords():
        b=sr.shape.bbox
        if b and not (b[2]<143.2 or b[0]>149.0 or b[3]<-44.2 or b[1]>-39.0):
            parts.append(shape(sr.shape.__geo_interface__))
    return unary_union(parts)
geoms={p:load(p) for p in sys.argv[1:]}
for g in geoms.values(): shapely.prepare(g)
print(f"{'point':26s} " + " ".join(f"{p.split('/')[-1][:22]:>24s}" for p in geoms))
for name,(lat,lon) in PTS.items():
    row=[("LAND " if g.contains(Point(lon,lat)) else "water") for g in geoms.values()]
    print(f"{name:26s} " + " ".join(f"{r:>24s}" for r in row))
