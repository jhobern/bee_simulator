"""Centre-sample a mask-resolution grid onto the hex grid, as unpack_mask does."""
import numpy as np
COL_STEP=0.8660254
ROWS=2720
WORLD_H=float(ROWS)
WORLD_W=WORLD_H*((4.8*83.2126)/(4.25*110.574))
COLS=int(WORLD_W/COL_STEP)+1
def to_hex(native):
    rows,cols=native.shape
    px,py=cols/WORLD_W, rows/WORLD_H
    xs=np.arange(COLS); ys=np.arange(ROWS)
    cx=xs*COL_STEP
    sx=np.clip((cx*px).astype(np.int32),0,cols-1)
    out=np.zeros((ROWS,COLS),bool)
    odd=(xs&1).astype(np.float32)*0.5
    for r in range(ROWS):
        cy=r+odd
        sy=np.clip((cy*py).astype(np.int32),0,rows-1)
        out[r]=native[sy,sx].astype(bool)
    return out
if __name__=="__main__":
    import sys
    a=np.load(sys.argv[1]); h=to_hex(a); np.save(sys.argv[2],h); print(sys.argv[2],h.shape,int(h.sum()))
