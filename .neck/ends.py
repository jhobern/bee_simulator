import numpy as np
a=np.load('.neck/ne_fine.npy')
lon0,lat0,lon1,lat1=147.25,-43.40,147.45,-43.20
H,W=a.shape
def lon_of(x): return lon0+(x+0.5)/W*(lon1-lon0)
def y_of(lat): return int((lat1-lat)/(lat1-lat0)*H)
for lat in (-43.2550,-43.2575,-43.2600,-43.2875,-43.2900,-43.2909,-43.2925,-43.2950):
    y=y_of(lat); xs=np.where(a[y])[0]
    runs=np.split(xs,np.where(np.diff(xs)!=1)[0]+1) if len(xs) else []
    print(f'{lat:.4f} NE runs {[(round(lon_of(r[0]),4),round(lon_of(r[-1]),4)) for r in runs]}')
