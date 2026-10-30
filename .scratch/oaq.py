import numpy as np, geopandas as gpd
from rasterio.features import rasterize
from rasterio.transform import from_bounds
TAS_N,TAS_S,TAS_W,TAS_E=-39.5,-43.75,143.7,148.5
cols,rows=4592,2720
gdf=gpd.read_file('/home/jonathan-hobern/Development/scratch/s12-spike/tasveg/LIST_TASVEG_50_STATEWIDE/TASVEG_5_0.shp',engine='pyogrio',columns=['VEGCODE'])
gdf=gdf[gdf.VEGCODE=='OAQ'].to_crs('EPSG:4326')
print('OAQ polys',len(gdf))
tr=from_bounds(TAS_W,TAS_S,TAS_E,TAS_N,cols,rows)
g=rasterize(((geom,1) for geom in gdf.geometry),out_shape=(rows,cols),transform=tr,fill=0,dtype='uint8')
np.save('.scratch/oaq.npy',g)
print('OAQ cells',int(g.sum()))
sites={'Tamar @ Legana':(147.05,-41.34),'Derwent @ Bridgewater':(147.23,-42.73),'Derwent @ Hobart':(147.33,-42.88),
'Macquarie Harbour':(145.45,-42.25),'Huon @ Huonville':(147.05,-43.03),'Lake Pedder':(146.10,-42.93),
'Great Lake':(146.74,-41.88),'Lake St Clair':(146.18,-42.10),'South Esk @ gorge':(147.12,-41.44),
'Mersey @ Devonport':(146.36,-41.19),'George Town':(146.83,-41.11),'Port Davey':(145.95,-43.32)}
def win(g,lon,lat,r=4):
    x=int((lon-TAS_W)/(TAS_E-TAS_W)*cols); y=int((TAS_N-lat)/(TAS_N-TAS_S)*rows)
    return int(g[max(0,y-r):y+r+1,max(0,x-r):x+r+1].max())
for k,(lo,la) in sites.items(): print(f'{k:24s} {win(g,lo,la)}')
