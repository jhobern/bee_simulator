import numpy as np
lab=np.load('.neck/lab.npy'); c0,c1,r0,r1=np.load('.neck/box.npy')
cols,rows=4592,2720
TAS_N,TAS_S,TAS_W,TAS_E=-39.5,-43.75,143.7,148.5
KX=(TAS_E-TAS_W)/cols*83.2126  # km per col
KY=(TAS_N-TAS_S)/rows*110.574
def ll(y,x): return (TAS_W+(c0+x)/cols*(TAS_E-TAS_W), TAS_N-(r0+y)/rows*(TAS_N-TAS_S))
A=np.argwhere(lab==3)  # north bruny
B=np.argwhere(lab==5)  # south bruny
# restrict to facing ends to keep it cheap
A=A[A[:,0]>A[:,0].max()-200]
B=B[B[:,0]<B[:,0].min()+200]
best=None
for ay,ax in A:
    d2=((B[:,0]-ay)*KY)**2+((B[:,1]-ax)*KX)**2
    i=d2.argmin()
    if best is None or d2[i]<best[0]:
        best=(d2[i],(ay,ax),(B[i,0],B[i,1]))
print('closest approach km', np.sqrt(best[0]))
print('north tip', ll(*best[1]), 'south tip', ll(*best[2]))
