import zlib, struct, numpy as np
d = zlib.decompress(open('src/sim/tasmania_mask.bin.zlib','rb').read())
magic, cols, rows = d[:4], *struct.unpack('<HH', d[4:8])
print(magic, cols, rows)
bits = np.unpackbits(np.frombuffer(d[8:], dtype=np.uint8))[:cols*rows].reshape(rows, cols)
TAS_N,TAS_S,TAS_W,TAS_E = -39.5,-43.75,143.7,148.5
def c_of(lon): return (lon-TAS_W)/(TAS_E-TAS_W)*cols
def r_of(lat): return (TAS_N-lat)/(TAS_N-TAS_S)*rows
print('cell km', (TAS_E-TAS_W)/cols*83.2126, (TAS_N-TAS_S)/rows*110.574)
# Bruny box
c0,c1 = int(c_of(147.05)), int(c_of(147.60))
r0,r1 = int(r_of(-43.00)), int(r_of(-43.60))
sub = bits[r0:r1, c0:c1]
print('box', c0,c1,r0,r1, sub.shape, sub.sum())
from scipy import ndimage
lab,n = ndimage.label(sub, structure=np.ones((3,3)))
sizes = ndimage.sum(sub, lab, range(1,n+1))
order = np.argsort(sizes)[::-1]
for i in order[:6]:
    l=i+1
    ys,xs = np.where(lab==l)
    print(f'comp {l} size {int(sizes[i])} lon {TAS_W+(c0+xs.min())/cols*(TAS_E-TAS_W):.4f}..{TAS_W+(c0+xs.max())/cols*(TAS_E-TAS_W):.4f} lat {TAS_N-(r0+ys.max())/rows*(TAS_N-TAS_S):.4f}..{TAS_N-(r0+ys.min())/rows*(TAS_N-TAS_S):.4f}')
np.save('.neck/bits.npy', bits)
np.save('.neck/lab.npy', lab)
np.save('.neck/box.npy', np.array([c0,c1,r0,r1]))
