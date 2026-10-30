import numpy as np, geopandas as gpd
from shapely.geometry import box as sbox
from rasterio import features
from rasterio.transform import from_bounds
lon0,lat0,lon1,lat1=147.25,-43.40,147.45,-43.20
W,H=1600,2400
tr=from_bounds(lon0,lat0,lon1,lat1,W,H)
g=gpd.GeoSeries([sbox(lon0,lat0,lon1,lat1)],crs='EPSG:4326').to_crs('EPSG:28355')
print('bbox 28355', g.total_bounds)
tv=gpd.read_file('/home/jonathan-hobern/Development/scratch/s12-spike/tasveg/LIST_TASVEG_50_STATEWIDE/TASVEG_5_0.shp', bbox=tuple(g.total_bounds))
print('TASVEG polys', len(tv))
tv=tv.to_crs('EPSG:4326')
b=features.rasterize(((geom,1) for geom in tv.geometry if geom is not None), out_shape=(H,W), transform=tr, fill=0, dtype='uint8')
np.save('.neck/tv_fine.npy',b); print('tasveg frac', b.mean())
a=np.load('.neck/ne_fine.npy')
from scipy import ndimage
for arr,name in ((a,'NE'),(b,'TASVEG')):
    lab,n=ndimage.label(arr,structure=np.ones((3,3)))
    sizes=ndimage.sum(arr,lab,range(1,n+1))
    print(name,'components',n,'top',sorted(sizes,reverse=True)[:4])
