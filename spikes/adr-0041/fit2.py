import json,collections
exec(open('fit.py').read().split('cat=collections')[0])
def cells(R): return {(r,c) for r in range(R[0],R[2]+1) for c in range(R[1],R[3]+1)}
def strips(R):
    r1,c1,r2,c2=R
    return {'T':cells((r1,c1,r1,c2)),'B':cells((r2,c1,r2,c2)),'L':cells((r1,c1,r2,c1)),'R':cells((r1,c2,r2,c2))}
stat=collections.Counter(); bad=[]
for k,c in enumerate(cases):
    S=tuple(c['s']); dr,dc=c['dr'],c['dc']; D=(S[0]+dr,S[1]+dc,S[2]+dr,S[3]+dc)
    cS=cells(S); cD=cells(D); U=cS|cD
    for i,R in enumerate(c['rr']):
        R=tuple(R); got=parse(res[k][i]); cR=cells(R)
        if not (cR&U) or cR<=cS or (cR<=cD and not cR&cS): continue
        edge=any(st<=U for st in strips(R).values())
        stat[(edge, got==R)]+=1
        if not edge and got!=R: bad.append((k,S,dr,dc,R,got))
print(stat); print(bad[:10])
