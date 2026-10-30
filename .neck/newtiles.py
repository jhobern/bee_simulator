import zlib,struct,numpy as np
def mask(p):
    d=zlib.decompress(open(p,'rb').read()); c,r=struct.unpack('<HH',d[4:8])
    return np.unpackbits(np.frombuffer(d[8:],dtype=np.uint8))[:c*r].reshape(r,c),c,r
old,c,r=mask('.neck/old_mask.zlib'); new,_,_=mask('src/sim/tasmania_mask.bin.zlib')
diff=np.argwhere((new==1)&(old==0)); print('cells added',len(diff))
# veg layer
d=zlib.decompress(open('src/sim/tasmania_veg.bin.zlib','rb').read())
vc,vr=struct.unpack('<HH',d[4:8]); veg=np.frombuffer(d[8:8+vc*vr],dtype=np.uint8).reshape(vr,vc)
TAS_N,TAS_S,TAS_W,TAS_E=-39.5,-43.75,143.7,148.5
KLAT,KLON=110.574,83.2126
WORLD_H=2720.0; WORLD_W=WORLD_H*(((TAS_E-TAS_W)*KLON)/((TAS_N-TAS_S)*KLAT))
COL=np.sqrt(3)/2; TAS_COLS=int(WORLD_W/COL)+1
# hexes whose centre lands on an added cell
px,py=c/WORLD_W, r/WORLD_H; vpx,vpy=vc/WORLD_W, vr/WORLD_H
addset=set(map(tuple,diff))
names=['Unmapped','WetEucalypt','DryEucalypt','Rainforest','NonEucalypt','Wetland','Scrub','HighlandTreeless','Moorland','NativeGrassland','Modified','OtherNatural']
from collections import Counter
cnt=Counter(); hexes=0
ys=sorted({y for y,_ in addset}); xs=sorted({x for _,x in addset})
for col in range(int(min(xs)/px/COL)-2, int(max(xs)/px/COL)+3):
    for row in range(int(min(ys)/py)-2, int(max(ys)/py)+3):
        cx=col*COL; cy=row+0.5*(col&1)
        sx=int(cx*px); sy=int(cy*py)
        if (sy,sx) in addset:
            hexes+=1
            cnt[names[veg[min(int(cy*vpy),vr-1),min(int(cx*vpx),vc-1)]]]+=1
print('hexes newly land',hexes,dict(cnt))
