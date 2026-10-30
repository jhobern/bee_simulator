import zlib,struct,numpy as np
from scipy import ndimage
def load(p):
    d=zlib.decompress(open(p,'rb').read()); c,r=struct.unpack('<HH',d[4:8])
    return np.unpackbits(np.frombuffer(d[8:],dtype=np.uint8))[:c*r].reshape(r,c),c,r
new,c,r=load('.neck/out/tasmania_mask.bin.zlib')
old,_,_=load('src/sim/tasmania_mask.bin.zlib')
print('cells added', int(new.sum()-old.sum()))
TAS_N,TAS_S,TAS_W,TAS_E=-39.5,-43.75,143.7,148.5
def cell(lon,lat): return int((TAS_N-lat)/(TAS_N-TAS_S)*r), int((lon-TAS_W)/(TAS_E-TAS_W)*c)
c0,c1=int((147.05-TAS_W)/(TAS_E-TAS_W)*c), int((147.60-TAS_W)/(TAS_E-TAS_W)*c)
r0,r1=int((TAS_N-(-43.00))/(TAS_N-TAS_S)*r), int((TAS_N-(-43.60))/(TAS_N-TAS_S)*r)
sub=new[r0:r1,c0:c1]
lab,n=ndimage.label(sub,structure=np.ones((3,3)))
sizes=ndimage.sum(sub,lab,range(1,n+1))
print('components now', sorted(map(int,sizes),reverse=True)[:5])
# Dennes Point & Adventure Bay same component?
for name,(lon,lat) in {'Dennes Point':(147.3570,-43.0770),'Adventure Bay':(147.3315,-43.3470)}.items():
    y,x=cell(lon,lat); print(name,'land',bool(new[y,x]),'label',int(lab[y-r0,x-c0]))
