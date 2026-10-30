import zlib,struct
import numpy as np
W,S,E,N=143.7,-43.75,148.5,-39.5
def load(p):
    raw=zlib.decompress(open(p,'rb').read()); cols,rows=struct.unpack('<HH',raw[4:8])
    return np.unpackbits(np.frombuffer(raw[8:],np.uint8))[:cols*rows].reshape(rows,cols)
ne=load('src/sim/tasmania_mask.bin.zlib')
osm=np.load('.scratch/coast/osm_land_mask.npy')
rows,cols=ne.shape
print("NE land",ne.sum(),"OSM land",osm.sum())
print("NE-only (would become sea)",int((ne&~osm).sum()),"OSM-only (would become land)",int((osm&~ne).sum()))
BOX={"derwent":(147.10,-43.05,147.60,-42.65),"macquarie":(145.15,-42.45,145.60,-42.05),
     "portdavey":(145.85,-43.45,146.40,-43.22),"tamar":(146.70,-41.45,147.15,-41.00),
     "bruny":(147.20,-43.40,147.45,-43.20)}
def idx(lon,lat): return int((lon-W)/(E-W)*cols), int((lat-N)/(S-N)*rows)
for n,(w,s,e,nn) in BOX.items():
    x0,y0=idx(w,nn); x1,y1=idx(e,s)
    a=ne[y0:y1,x0:x1]; b=osm[y0:y1,x0:x1]
    print(f"{n:10s} NE land {a.mean()*100:5.1f}%  OSM land {b.mean()*100:5.1f}%  NE-only {int((a&~b).sum()):6d}  OSM-only {int((b&~a).sum()):6d}")
