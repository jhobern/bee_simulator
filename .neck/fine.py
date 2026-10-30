import numpy as np, geopandas as gpd
from rasterio import features
from rasterio.transform import from_bounds
box=(147.25,-43.40,147.45,-43.20)  # lon0,lat0,lon1,lat1
W,H=1600,2400  # ~14 m x ~9 m cells
tr=from_bounds(box[0],box[1],box[2],box[3],W,H)
def rast(gdf):
    geoms=[g for g in gdf.geometry if g is not None]
    return features.rasterize(((g,1) for g in geoms), out_shape=(H,W), transform=tr, fill=0, all_touched=False, dtype='uint8')
ne=gpd.read_file('.scratch/ne_10m_land/ne_10m_land.shp', bbox=box)
print('NE polys', len(ne))
a=rast(ne); np.save('.neck/ne_fine.npy',a)
tv=gpd.read_file('/home/jonathan-hobern/Development/scratch/s12-spike/tasveg/LIST_TASVEG_50_STATEWIDE/TASVEG_5_0.shp', bbox=box)
print('TASVEG polys', len(tv), tv.crs)
tv=tv.to_crs('EPSG:4326')
b=rast(tv); np.save('.neck/tv_fine.npy',b)
# report, per fine row, the land columns in the neck latitude band
for arr,name in ((a,'NE'),(b,'TASVEG')):
    print(name,'land frac', arr.mean())
