import numpy as np, zlib, struct, sys
sys.path.insert(0,'.scratch')
exec(open('.scratch/sites.py').read().split("land,c,r=mask")[0])
import subprocess
# rebuild components
from shapely.ops import unary_union
sys.path.insert(0,'tools')
import importlib.util
spec=importlib.util.spec_from_file_location('bt','tools/bake_tasmania.py'); bt=importlib.util.module_from_spec(spec); spec.loader.exec_module(bt)
W,S,E,N=143.7,-43.75,148.5,-39.5; cols,rows=4592,2720
land,c,r=mask('src/sim/tasmania_mask.bin.zlib'); L=to_hex(land,c,r); n=L.sum()
def pct(grid):
    g=np.frombuffer(bytes(grid),np.uint8).reshape(rows,cols).astype(bool)
    H=to_hex(g,cols,rows); return 100*(L&H).sum()/n
lakes=bt.load_geoms(['.scratch/ne_10m_lakes/ne_10m_lakes'],W,S,E,N)
hl=bt.highland_lakes_geom(); lakes=unary_union([lakes,hl])
osm_lakes,osm_ways=bt.osm_water_geoms('tools/data/tas_water.geojson')
lk=bt.rasterize_polygons(unary_union([lakes,osm_lakes]),cols,rows,W,S,E,N)
print(f'lake polygons           {pct(lk):.3f}%')
oaq=bt.tasveg_sea_grid('/home/jonathan-hobern/Development/scratch/s12-spike/tasveg/LIST_TASVEG_50_STATEWIDE/TASVEG_5_0.shp',cols,rows,W,S,E,N)
print(f'TASVEG OAQ              {pct(oaq):.3f}%')
trunks=bt.load_geoms(['.scratch/ne_10m_rivers_lake_centerlines/ne_10m_rivers_lake_centerlines','.scratch/ne_10m_rivers_australia/ne_10m_rivers_australia'],W,S,E,N)
tr_raw=bt.rasterize_lines(trunks,cols,rows,W,S,E,N)
print(f'trunk rivers raw        {pct(tr_raw):.3f}%')
tr=bt.dilate(tr_raw,cols,rows)
print(f'trunk rivers dilated    {pct(tr):.3f}%')
np.save('.scratch/tr.npy',np.frombuffer(bytes(tr),np.uint8).reshape(rows,cols))
