import sys, struct, zlib
sys.path.insert(0,'tools')
import numpy as np
from bake_landscape import TAS_COLS, TAS_ROWS, COL_STEP, WORLD_W, WORLD_H, TAS_N, TAS_S, TAS_W, TAS_E

def mask(path, magic):
    raw = zlib.decompress(open(path,'rb').read()); assert raw[:4]==magic, raw[:4]
    c,r = struct.unpack('<HH', raw[4:8])
    return np.unpackbits(np.frombuffer(raw[8:],dtype=np.uint8))[:c*r].reshape(r,c).astype(np.uint8)

def bytes_layer(path, magic, hdr=8):
    raw = zlib.decompress(open(path,'rb').read()); assert raw[:4]==magic
    c,r = struct.unpack('<HH', raw[4:8])
    return np.frombuffer(raw[hdr:],dtype=np.uint8).reshape(r,c)

def resample(native):
    rows, cols = native.shape
    px, py = cols/WORLD_W, rows/WORLD_H
    xs = np.arange(TAS_COLS)
    sx = np.clip((xs*COL_STEP*px).astype(int), 0, cols-1)
    out = np.zeros((TAS_ROWS, TAS_COLS), dtype=native.dtype)
    for y in range(TAS_ROWS):
        cy = y + 0.5*(xs & 1)
        sy = np.clip((cy*py).astype(int), 0, rows-1)
        out[y] = native[sy, sx]
    return out

def region_grid():
    xs = np.arange(TAS_COLS)
    lon = TAS_W + (TAS_E-TAS_W)*(xs*COL_STEP)/WORLD_W
    out = np.empty((TAS_ROWS, TAS_COLS), dtype=object)
    for y in range(TAS_ROWS):
        cy = y + 0.5*(xs & 1)
        lat = TAS_N + (TAS_S-TAS_N)*cy/WORLD_H
        r = np.full(TAS_COLS, "Midlands", dtype=object)
        r[lon > 147.8] = "EastCoast"
        r[lat < -42.6] = "South"
        r[lon < 145.6] = "WestCoast"
        m = (lat > -41.5) & (lon >= 145.0) & (lon < 147.0); r[m] = "NorthWest"
        m = (lon >= 145.9) & (lon <= 147.0) & (lat >= -42.3) & (lat <= -41.4); r[m] = "Highlands"
        r[lat > -40.4] = "BassStrait"
        out[y] = r
    return out
