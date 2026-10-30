import zlib,struct,numpy as np
from collections import deque
d=zlib.decompress(open('src/sim/tasmania_mask.bin.zlib','rb').read())
cols,rows=struct.unpack('<HH',d[4:8])
bits=np.unpackbits(np.frombuffer(d[8:],dtype=np.uint8))[:cols*rows].reshape(rows,cols).copy()
TAS_N,TAS_S,TAS_W,TAS_E=-39.5,-43.75,143.7,148.5
KLAT,KLON=110.574,83.2126
MAP_W_KM=(TAS_E-TAS_W)*KLON; MAP_H_KM=(TAS_N-TAS_S)*KLAT
TAS_ROWS=2720; COL_STEP=np.sqrt(3)/2
WORLD_H=float(TAS_ROWS); WORLD_W=WORLD_H*(MAP_W_KM/MAP_H_KM)
TAS_COLS=int(WORLD_W/COL_STEP)+1
px,py=cols/WORLD_W, rows/WORLD_H
NECK=[(-43.2555,147.3630),(-43.2575,147.36215),(-43.2625,147.3567),(-43.2675,147.35115),
      (-43.2725,147.3458),(-43.2775,147.34075),(-43.2825,147.33625),(-43.2875,147.33125),
      (-43.2909,147.3275),(-43.2920,147.3190)]
def corridor(half_m):
    g=bits.copy()
    lats=[p[0] for p in NECK]; lons=[p[1] for p in NECK]; m=0.01
    x0=int((min(lons)-m-TAS_W)/(TAS_E-TAS_W)*cols); x1=int((max(lons)+m-TAS_W)/(TAS_E-TAS_W)*cols)+1
    y0=int((TAS_N-(max(lats)+m))/(TAS_N-TAS_S)*rows); y1=int((TAS_N-(min(lats)-m))/(TAS_N-TAS_S)*rows)+1
    xs=np.arange(x0,x1); ys=np.arange(y0,y1)
    lon=TAS_W+(TAS_E-TAS_W)*(xs+0.5)/cols; lat=TAS_N+(TAS_S-TAS_N)*(ys+0.5)/rows
    PX=lon*KLON; PY=lat*KLAT
    gx,gy=np.meshgrid(PX,PY)
    best=np.full(gx.shape,1e9)
    for (alat,alon),(blat,blon) in zip(NECK,NECK[1:]):
        ax,ay=alon*KLON,alat*KLAT; dx,dy=blon*KLON-ax,blat*KLAT-ay
        t=np.clip(((gx-ax)*dx+(gy-ay)*dy)/(dx*dx+dy*dy),0,1)
        ex,ey=gx-(ax+t*dx),gy-(ay+t*dy)
        best=np.minimum(best,np.hypot(ex,ey))
    add=(best<=half_m/1000.0)
    g[y0:y1,x0:x1]|=add.astype(np.uint8)
    return g,int(add.sum()-(bits[y0:y1,x0:x1]&add).sum())
def tile_of(lon,lat):
    # invert: world coords then hex_at -- approximate by nearest centre scan
    wx=(lon-TAS_W)/(TAS_E-TAS_W)*WORLD_W; wy=(TAS_N-lat)/(TAS_N-TAS_S)*WORLD_H
    col=int(round(wx/COL_STEP)); row=int(round(wy-0.5*(col&1)))
    return col,row
def connected(g):
    def land(c,r):
        if not(0<=c<TAS_COLS and 0<=r<TAS_ROWS): return False
        cx=c*COL_STEP; cy=r+0.5*(c&1)
        sx=min(max(int(cx*px),0),cols-1); sy=min(max(int(cy*py),0),rows-1)
        return bool(g[sy,sx])
    start=tile_of(147.3570,-43.0770); goal=tile_of(147.3315,-43.3470)
    assert land(*start) and land(*goal), (land(*start),land(*goal))
    seen={start}; q=deque([start])
    while q:
        c,r=q.popleft()
        if (c,r)==goal: return True,len(seen)
        nb=[(c+1,r),(c+1,r+1),(c,r+1),(c-1,r+1),(c-1,r),(c,r-1)] if c&1 else \
           [(c+1,r-1),(c+1,r),(c,r+1),(c-1,r),(c-1,r-1),(c,r-1)]
        for n in nb:
            if n not in seen and land(*n):
                seen.add(n); q.append(n)
    return False,len(seen)
for half in (85,100,110,126,140,160):
    g,added=corridor(half)
    ok,n=connected(g)
    print(f'half {half} m  width {2*half} m  added {added} cells  connected={ok} reached={n}')
