import geopandas as gpd
from shapely.geometry import Point
gdf=gpd.read_file('/home/jonathan-hobern/Development/scratch/s12-spike/tasveg/LIST_TASVEG_50_STATEWIDE/TASVEG_5_0.shp',engine='pyogrio',columns=['VEGCODE','VEGCODE_D','VEG_GROUP']).to_crs('EPSG:4326')
sites={'Derwent @ Bridgewater':(147.23,-42.73),'Derwent @ Hobart':(147.33,-42.88),'Macquarie Harbour':(145.45,-42.25),'Tamar @ Legana':(147.05,-41.34)}
import shapely
sidx=gdf.sindex
for k,(lo,la) in sites.items():
    p=Point(lo,la)
    hits=gdf.iloc[list(sidx.query(p.buffer(0.01)))]
    hits=hits[hits.geometry.intersects(p.buffer(0.01))]
    print(k, sorted(set(zip(hits.VEGCODE,hits.VEGCODE_D))))
