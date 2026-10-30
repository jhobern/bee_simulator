import sys
import numpy as np
sys.path.insert(0,'.scratch/coast')
from hexprobe import tile
ne=np.load('.scratch/hex_land.npy'); osm=np.load('.scratch/coast/hex_land_osm.npy')
water=np.load('.scratch/hex_water.npy')
BOX={"derwent":(147.05,-43.10,147.65,-42.60),"macquarie":(145.10,-42.50,145.65,-42.00),
     "portdavey":(145.80,-43.50,146.45,-43.20),"upper-derwent":(147.15,-42.85,147.45,-42.60)}
name=sys.argv[1]; w,s,e,n=BOX[name]
x0,y0=tile(w,n); x1,y1=tile(e,s)
sx=max(1,(x1-x0)//110); sy=max(1,(y1-y0)//50)
print("key: '#' both land  '.' both sea  'O' OSM-only land  'N' NE-only land  '~' inland water (NE)")
for y in range(y0,y1,sy):
    row=""
    for x in range(x0,x1,sx):
        a,b=ne[y,x],osm[y,x]
        if a and b: row+="~" if water[y,x] else "#"
        elif a: row+="N"
        elif b: row+="O"
        else: row+="."
    print(row)
