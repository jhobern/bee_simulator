import sys
import numpy as np
TAS_N,TAS_S,TAS_W,TAS_E=-39.5,-43.75,143.7,148.5
ROWS=2720; COL_STEP=0.8660254
WORLD_H=float(ROWS)
WORLD_W=WORLD_H*(((TAS_E-TAS_W)*83.2126)/((TAS_N-TAS_S)*110.574))
COLS=int(WORLD_W/COL_STEP)+1
def tile(lon,lat):
    x=(lon-TAS_W)/(TAS_E-TAS_W)*WORLD_W
    y=(lat-TAS_N)/(TAS_S-TAS_N)*WORLD_H
    col=int(round(x/COL_STEP)); col=max(0,min(COLS-1,col))
    row=int(round(y-0.5*(col&1))); row=max(0,min(ROWS-1,row))
    return col,row
PTS = {
 "Derwent @ Bridgewater":   (-42.7450, 147.2470),
 "Derwent @ Hobart (mid)":  (-42.8850, 147.3480),
 "Derwent @ Taroona":       (-42.9450, 147.3600),
 "Macquarie Hbr centre":    (-42.2500, 145.3500),
 "Macquarie Hbr @ Strahan": (-42.1700, 145.3400),
 "Port Davey entrance":     (-43.3500, 145.9700),
 "Bathurst Harbour":        (-43.3350, 146.1300),
 "Hobart CBD":              (-42.8820, 147.3270),
 "Launceston CBD":          (-41.4390, 147.1360),
}
if __name__=="__main__":
    grids={n:np.load(f".scratch/{n}.npy") for n in ("hex_land","hex_water")}
    print(f"COLS={COLS}")
    for name,(lat,lon) in PTS.items():
        c,r=tile(lon,lat)
        s=" ".join(f"{n}={'1' if g[r,c] else '.'}" for n,g in grids.items())
        print(f"{name:26s} ({c},{r}) {s}")
