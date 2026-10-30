import numpy as np, sys, importlib.util
exec(open('.scratch/sites.py').read().split("land,c,r=mask")[0])
spec=importlib.util.spec_from_file_location('bt','tools/bake_tasmania.py'); bt=importlib.util.module_from_spec(spec); spec.loader.exec_module(bt)
from shapely.ops import unary_union
W,S,E,N=143.7,-43.75,148.5,-39.5; cols,rows=4592,2720
L=np.load('.scratch/hex_land.npy'); n=L.sum()
def hexify(grid):
    g=np.frombuffer(bytes(grid),np.uint8).reshape(rows,cols).astype(bool)
    return to_hex(g,cols,rows)
oaq=hexify(bt.tasveg_sea_grid('/home/jonathan-hobern/Development/scratch/s12-spike/tasveg/LIST_TASVEG_50_STATEWIDE/TASVEG_5_0.shp',cols,rows,W,S,E,N))
lakes=bt.load_geoms(['.scratch/ne_10m_lakes/ne_10m_lakes'],W,S,E,N)
hl=bt.highland_lakes_geom(); osm_lakes,_=bt.osm_water_geoms('tools/data/tas_water.geojson')
lk=hexify(bt.rasterize_polygons(unary_union([lakes,hl,osm_lakes]),cols,rows,W,S,E,N))
trunks=bt.load_geoms(['.scratch/ne_10m_rivers_lake_centerlines/ne_10m_rivers_lake_centerlines','.scratch/ne_10m_rivers_australia/ne_10m_rivers_australia'],W,S,E,N)
tr1=hexify(bt.dilate(bt.rasterize_lines(trunks,cols,rows,W,S,E,N),cols,rows))
for name,g in [('OAQ',oaq),('lake polys',lk),('OAQ|lakes',oaq|lk),('OAQ|trunk',oaq|tr1),('OAQ|lakes|trunk',oaq|lk|tr1)]:
    print(f'{name:18s} {100*(L&g).sum()/n:.3f}%')
np.save('.scratch/h_oaq.npy',oaq); np.save('.scratch/h_lk.npy',lk); np.save('.scratch/h_tr.npy',tr1)
def tile_of(lon,lat):
    fx=(lon-TAS_W)/(TAS_E-TAS_W)*WORLD_W; x=int(round(fx/COL_STEP))
    fy=(TAS_N-lat)/(TAS_N-TAS_S)*WORLD_H; y=int(round(fy-(0.5 if x%2 else 0.0))); return x,y
sites=[('Tamar @ Legana',147.05,-41.34),('Derwent @ Bridgewater',147.23,-42.73),('Derwent @ Hobart',147.33,-42.88),
('Macquarie Harbour',145.45,-42.25),('Huon @ Huonville',147.05,-43.03),('Lake Pedder',146.10,-42.93),
('Great Lake',146.74,-41.88),('Lake St Clair',146.18,-42.10),('South Esk @ gorge',147.12,-41.44),('Mersey @ Devonport',146.36,-41.19)]
print(f"{'site':24s} sea oaq lk trunk")
for k,lo,la in sites:
    x,y=tile_of(lo,la); sl=(slice(max(0,y-3),y+4),slice(max(0,x-3),x+4))
    print(f'{k:24s}  {int(~L[sl].all())}   {int(oaq[sl].max())}   {int(lk[sl].max())}   {int(tr1[sl].max())}')
