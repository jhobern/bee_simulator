import json, time
import numpy as np, shapely
from shapely.geometry import shape
W,S,E,N=143.7,-43.75,148.5,-39.5
cols,rows=4592,2720
geom=shape(json.load(open('.scratch/coast/osm_land.geojson'))['geometry'])
shapely.prepare(geom)
lons=W+(E-W)*(np.arange(cols)+0.5)/cols
out=np.zeros((rows,cols),np.uint8)
t=time.time()
for y in range(rows):
    lat=N+(S-N)*(y+0.5)/rows
    out[y]=shapely.contains_xy(geom,lons,np.full(cols,lat))
print("rasterised in %.1fs, land cells %d"%(time.time()-t,out.sum()))
np.save('.scratch/coast/osm_land_mask.npy',out)
