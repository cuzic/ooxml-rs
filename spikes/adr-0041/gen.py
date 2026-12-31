import random, json
random.seed(41)
def col(c): return chr(64+c)
def a1(r,c): return f"{col(c)}{r}"
def rng(r1,c1,r2,c2): return a1(r1,c1) if (r1,c1)==(r2,c2) else f"{a1(r1,c1)}:{a1(r2,c2)}"
cases=[]
N=12
for i in range(240):
    h=random.randint(1,3); w=random.randint(1,3)
    r1=random.randint(1,N-h+1); c1=random.randint(1,N-w+1)
    while True:
        dr=random.randint(-4,4); dc=random.choice([0,0,random.randint(-3,3)])
        if (dr,dc)!=(0,0) and 1<=r1+dr and r1+dr+h-1<=N and 1<=c1+dc and c1+dc+w-1<=N: break
    S=(r1,c1,r1+h-1,c1+w-1)
    refs=set()
    # refs near S/D: random ranges overlapping bbox of S∪D
    lo_r=max(1,min(r1,r1+dr)-2); hi_r=min(N,max(r1+h-1,r1+dr+h-1)+2)
    lo_c=max(1,min(c1,c1+dc)-2); hi_c=min(N,max(c1+w-1,c1+dc+w-1)+2)
    while len(refs)<70:
        a=random.randint(lo_r,hi_r); b=random.randint(lo_r,hi_r); c=random.randint(lo_c,hi_c); d=random.randint(lo_c,hi_c)
        refs.add((min(a,b),min(c,d),max(a,b),max(c,d)))
    refs=sorted(refs)
    cases.append(dict(S=rng(*S),D=a1(r1+dr,c1+dc),dr=dr,dc=dc,s=S,refs=[rng(*x) for x in refs],rr=refs))
json.dump(cases,open('cases.json','w'))
with open('cases.txt','w') as f:
    for k,c in enumerate(cases):
        f.write(f"{k};{c['S']};{c['D']};{','.join(c['refs'])}\n")
