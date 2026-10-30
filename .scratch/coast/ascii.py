import sys
import numpy as np
sys.path.insert(0,'.scratch/coast')
from hexprobe import tile, COLS, ROWS
land=np.load('.scratch/hex_land.npy'); water=np.load('.scratch/hex_water.npy')
BOX={"derwent":(147.05,-43.10,147.65,-42.60),"macquarie":(145.10,-42.50,145.65,-42.00),
     "portdavey":(145.80,-43.50,146.45,-43.20)}
name=sys.argv[1]; w,s,e,n=BOX[name]
x0,y0=tile(w,n); x1,y1=tile(e,s)
sx=max(1,(x1-x0)//110); sy=max(1,(y1-y0)//55)
for y in range(y0,y1,sy):
    row=""
    for x in range(x0,x1,sx):
        row += "~" if water[y,x] else ("#" if land[y,x] else ".")
    print(row)
print(f"{name}: cols {x0}-{x1} rows {y0}-{y1}; '#'=land '~'=inland water '.'=sea")
