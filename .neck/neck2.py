import numpy as np
b=np.load('.neck/tv_fine.npy'); a=np.load('.neck/ne_fine.npy')
lon0,lat0,lon1,lat1=147.25,-43.40,147.45,-43.20
H,W=b.shape
KX=(lon1-lon0)/W*83.2126*1000
def lon_of(x): return lon0+(x+0.5)/W*(lon1-lon0)
def lat_of(y): return lat1-(y+0.5)/H*(lat1-lat0)
for y in range(660,1120,10):
    xs=np.where(b[y])[0]
    runs=np.split(xs, np.where(np.diff(xs)!=1)[0]+1) if len(xs) else []
    # the spit run: east of 147.33
    sel=[r for r in runs if lon_of(r[0])>147.325]
    nea=np.where(a[y])[0]
    nesel=[r for r in (np.split(nea,np.where(np.diff(nea)!=1)[0]+1) if len(nea) else []) if lon_of(r[0])>147.325]
    print(f'{lat_of(y):.4f} tv={[(round(lon_of(r[0]),4),round(lon_of(r[-1]),4),round(len(r)*KX)) for r in sel]} ne={[(round(lon_of(r[0]),4),round(len(r)*KX)) for r in nesel]}')
