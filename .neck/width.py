import numpy as np
b=np.load('.neck/tv_fine.npy')
lon0,lat0,lon1,lat1=147.25,-43.40,147.45,-43.20
H,W=b.shape; KX=(lon1-lon0)/W*83.2126*1000
def lat_of(y): return lat1-(y+0.5)/H*(lat1-lat0)
def lon_of(x): return lon0+(x+0.5)/W*(lon1-lon0)
ws=[]
for y in range(H):
    lat=lat_of(y)
    if not (-43.2909 <= lat <= -43.2575): continue
    xs=np.where(b[y])[0]
    if not len(xs): continue
    runs=[r for r in np.split(xs,np.where(np.diff(xs)!=1)[0]+1) if lon_of(r[0])>147.325]
    if not runs: continue
    ws.append(max(len(r) for r in runs)*KX)
ws=np.array(ws)
print('rows',len(ws),'min %.0f mean %.0f median %.0f max %.0f'%(ws.min(),ws.mean(),np.median(ws),ws.max()))
