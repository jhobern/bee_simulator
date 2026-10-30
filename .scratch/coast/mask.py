import sys, zlib, struct
import numpy as np
W,S,E,N=143.7,-43.75,148.5,-39.5
def load(p):
    raw=zlib.decompress(open(p,'rb').read())
    magic=raw[:4]; cols,rows=struct.unpack('<HH',raw[4:8])
    bits=np.unpackbits(np.frombuffer(raw[8:],np.uint8))[:cols*rows]
    return magic.decode(), bits.reshape(rows,cols)
PTS = {
 "Derwent @ Bridgewater":   (-42.7450, 147.2470),
 "Derwent @ Hobart (mid)":  (-42.8850, 147.3480),
 "Derwent @ Taroona":       (-42.9450, 147.3600),
 "Macquarie Hbr centre":    (-42.2500, 145.3500),
 "Macquarie Hbr @ Strahan": (-42.1700, 145.3400),
 "Port Davey entrance":     (-43.3500, 145.9700),
 "Bathurst Harbour":        (-43.3350, 146.1300),
 "Hobart CBD":              (-42.8820, 147.3270),
}
grids={}
for p in sys.argv[1:]:
    m,g=load(p); grids[m]=g; print(p,m,g.shape,"set:",int(g.sum()))
print()
hdr=" ".join(f"{m:>8s}" for m in grids)
print(f"{'point':26s} {hdr}")
for name,(lat,lon) in PTS.items():
    row=[]
    for m,g in grids.items():
        x=int((lon-W)/(E-W)*g.shape[1]); y=int((lat-N)/(S-N)*g.shape[0])
        row.append("1" if g[y,x] else ".")
    print(f"{name:26s} " + " ".join(f"{r:>8s}" for r in row))
