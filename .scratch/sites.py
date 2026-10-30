import numpy as np, zlib, struct
TAS_N,TAS_S,TAS_W,TAS_E=-39.5,-43.75,143.7,148.5
COL_STEP=np.sqrt(3)/2
WORLD_H=2720.0
WORLD_W=WORLD_H*((TAS_E-TAS_W)*83.2126)/((TAS_N-TAS_S)*110.574)
TAS_ROWS=2720; TAS_COLS=int(WORLD_W/COL_STEP)+1
def mask(path):
    d=zlib.decompress(open(path,'rb').read()); c,r=struct.unpack('<HH',d[4:8])
    return np.unpackbits(np.frombuffer(d[8:],dtype=np.uint8))[:c*r].reshape(r,c).astype(bool),c,r
def to_hex(g,c,r):
    px,py=c/WORLD_W,r/WORLD_H
    xs=np.arange(TAS_COLS); ys=np.arange(TAS_ROWS)
    cx=xs*COL_STEP; 
    sx=np.clip((cx*px).astype(int),0,c-1)
    out=np.zeros((TAS_ROWS,TAS_COLS),bool)
    for y in range(TAS_ROWS):
        cy=y+np.where(xs%2==1,0.5,0.0)
        sy=np.clip((cy*py).astype(int),0,r-1)
        out[y]=g[sy,sx]
    return out
land,c,r=mask('src/sim/tasmania_mask.bin.zlib'); L=to_hex(land,c,r)
wat,c,r=mask('src/sim/tasmania_water.bin.zlib'); Wg=to_hex(wat,c,r)
cre,c,r=mask('src/sim/tasmania_creek.bin.zlib'); C=to_hex(cre,c,r)
np.save('.scratch/hex_land.npy',L); np.save('.scratch/hex_water.npy',Wg); np.save('.scratch/hex_creek.npy',C)
n=L.sum()
print(f'land hexes {n}  inland water {100*(L&Wg).sum()/n:.3f}%  creek {100*(L&C).sum()/n:.3f}%  drinkable-or-water {100*(L&(Wg|C)).sum()/n:.3f}%')
def tile_of(lon,lat):
    # mirror of tasmania::tile_of_lonlat
    fx=(lon-TAS_W)/(TAS_E-TAS_W)*WORLD_W
    x=int(round(fx/COL_STEP))
    fy=(TAS_N-lat)/(TAS_N-TAS_S)*WORLD_H
    y=int(round(fy-(0.5 if x%2 else 0.0)))
    return x,y
sites=[('Tamar @ Legana',147.05,-41.34),('Derwent @ Bridgewater',147.23,-42.73),('Derwent @ Hobart',147.33,-42.88),
('Macquarie Harbour',145.45,-42.25),('Huon @ Huonville',147.05,-43.03),('Lake Pedder',146.10,-42.93),
('Great Lake',146.74,-41.88),('Lake St Clair',146.18,-42.10),('South Esk @ gorge',147.12,-41.44),
('Mersey @ Devonport',146.36,-41.19)]
print(f"{'site':24s} water creek  (hex r=3)")
for k,lo,la in sites:
    x,y=tile_of(lo,la)
    w=int(Wg[max(0,y-3):y+4,max(0,x-3):x+4].max()); cc=int(C[max(0,y-3):y+4,max(0,x-3):x+4].max())
    print(f'{k:24s}   {w}     {cc}   at ({x},{y})')
