import sys; sys.path.insert(0,'tools'); sys.path.insert(0,'.scratch')
import numpy as np
from bake_tasmania import load_geoms, osm_water_geoms, rasterize_lines
from verify import resample, mask
W,S,E,N = 143.7,-43.75,148.5,-39.5
cols,rows = 4592,2720
rivers = load_geoms(['.scratch/ne_10m_rivers_lake_centerlines/ne_10m_rivers_lake_centerlines',
                     '.scratch/ne_10m_rivers_australia/ne_10m_rivers_australia'], W,S,E,N)
from shapely.ops import unary_union
_, ways = osm_water_geoms('tools/data/tas_water.geojson')
rivers = unary_union([rivers, ways])
g = np.frombuffer(bytes(rasterize_lines(rivers, cols, rows, W,S,E,N)), dtype=np.uint8).reshape(rows,cols)
np.save('.scratch/creek_raw.npy', g)
land = resample(mask('src/sim/tasmania_mask.bin.zlib', b'TASM')).astype(bool); n=land.sum()
water = resample(mask('src/sim/tasmania_water.bin.zlib', b'TASW')).astype(bool)
import zlib,struct
def rep(name, d):
    hx = resample(d).astype(bool)
    z = len(zlib.compress(b'TASC'+struct.pack('<HH',cols,rows)+np.packbits(d.reshape(-1)).tobytes(),9))
    print(f'{name:14s} cells {d.sum():>8,}  creek {100*(hx&land).sum()/n:6.2f}%  drinkable {100*((hx|water)&land).sum()/n:6.2f}%  zlib {z:,}')
def roll(a,dy,dx): return np.roll(np.roll(a,dy,0),dx,1)
rep('raw', g)
rep('x1', g|roll(g,0,1)|roll(g,0,-1))
rep('plus', g|roll(g,0,1)|roll(g,0,-1)|roll(g,1,0)|roll(g,-1,0))
rep('x2', g|roll(g,0,1)|roll(g,0,-1)|roll(g,0,2)|roll(g,0,-2))
d3 = g.copy()
for dy in (-1,0,1):
    for dx in (-1,0,1): d3 |= roll(g,dy,dx)
rep('3x3', d3)
