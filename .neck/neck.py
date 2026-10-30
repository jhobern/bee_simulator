import numpy as np
a=np.load('.neck/ne_fine.npy'); b=np.load('.neck/tv_fine.npy')
lon0,lat0,lon1,lat1=147.25,-43.40,147.45,-43.20
H,W=b.shape
def lon_of(x): return lon0+(x+0.5)/W*(lon1-lon0)
def lat_of(y): return lat1-(y+0.5)/H*(lat1-lat0)
print('row lat  tasveg_width_m  tasveg_lon_span   ne_width_m')
KX=(lon1-lon0)/W*83.2126*1000
for y in range(0,H,25):
    xs=np.where(b[y])[0]; xa=np.where(a[y])[0]
    if len(xs)==0: continue
    # width of the contiguous run(s)
    runs=np.split(xs, np.where(np.diff(xs)!=1)[0]+1)
    wmax=max(len(r) for r in runs)
    if wmax*KX < 2000:
        print(f'{y:5d} {lat_of(y):.4f} tv_runs={[(round(lon_of(r[0]),4),round(len(r)*KX)) for r in runs]} ne_cols={len(xa)}')
