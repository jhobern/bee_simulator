import numpy as np
exec(open('.scratch/sites.py').read().split("land,c,r=mask")[0])
L=np.load('.scratch/hex_land.npy'); Wg=np.load('.scratch/hex_water.npy'); C=np.load('.scratch/hex_creek.npy')
def tile_of(lon,lat):
    fx=(lon-TAS_W)/(TAS_E-TAS_W)*WORLD_W
    x=int(round(fx/COL_STEP))
    fy=(TAS_N-lat)/(TAS_N-TAS_S)*WORLD_H
    y=int(round(fy-(0.5 if x%2 else 0.0)))
    return x,y
for name,lat,lons in [('Macquarie Harbour',-42.25,np.arange(145.20,145.65,0.01)),
                      ('Derwent @ Hobart',-42.88,np.arange(147.25,147.45,0.005)),
                      ('Derwent @ Bridgewater',-42.73,np.arange(147.15,147.32,0.005))]:
    row=''
    for lo in lons:
        x,y=tile_of(lo,lat)
        row += '.' if not L[y,x] else ('W' if Wg[y,x] else ('c' if C[y,x] else '#'))
    print(f'{name:22s} {row}')
