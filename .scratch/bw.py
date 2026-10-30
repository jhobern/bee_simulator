import json
from shapely.geometry import shape, Point
pt=Point(147.23,-42.73).buffer(0.008)
fc=json.load(open('tools/data/tas_water.geojson'))
hits={}
for f in fc['features']:
    g=shape(f['geometry'])
    if g.intersects(pt):
        k=(f['properties']['kind'],f['properties'].get('waterway'))
        hits[k]=hits.get(k,0)+1
print('Bridgewater 147.23,-42.73 ->',hits)
for lo,la,name in [(147.33,-42.88,'Hobart'),(145.45,-42.25,'MacqHarbour'),(147.05,-41.34,'Legana')]:
    pt=Point(lo,la).buffer(0.008); h={}
    for f in fc['features']:
        g=shape(f['geometry'])
        if g.intersects(pt):
            k=(f['properties']['kind'],f['properties'].get('waterway')); h[k]=h.get(k,0)+1
    print(name,'->',h)
