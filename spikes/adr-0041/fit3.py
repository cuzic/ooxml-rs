import json,re,collections
M=1048576; MC=16384
cases=json.load(open('cases3.json'))
res=collections.defaultdict(dict)
for l in open('out3.txt'):
    k,i,f=l.rstrip('\n').split('|',2); res[int(k)][int(i)]=f
def cn(s): return ord(s)-64
def pr(x):
    a,b=x.split(':')
    if a.isdigit(): return (int(a),1,int(b),MC)
    return (1,cn(a),M,cn(b))
def parse(f):
    x=re.fullmatch(r'=SUM\((.*)\)',f)[1]
    return 'REF' if '#REF' in x else pr(x)
def inside(R,B): return B[0]<=R[0] and B[1]<=R[1] and R[2]<=B[2] and R[3]<=B[3]
def inter(R,B): return not (R[2]<B[0] or B[2]<R[0] or R[3]<B[1] or B[3]<R[1])
def edge_in(R,S,D):
    r1,c1,r2,c2=R
    lines=[(r1,c1,r1,c2),(r2,c1,r2,c2),(r1,c1,r2,c1),(r1,c2,r2,c2)]
    # a line lies in S∪D (rectangles): check cell-wise only for small lines
    def covered(L):
        n=(L[2]-L[0]+1)*(L[3]-L[1]+1)
        if n>64: return False
        return all(inside((r,c,r,c),S) or inside((r,c,r,c),D) for r in range(L[0],L[2]+1) for c in range(L[1],L[3]+1))
    return any(covered(L) for L in lines)
st=collections.Counter(); ex=[]
for k,c in enumerate(cases):
    S=tuple(c['s']); dr,dc=c['dr'],c['dc']; D=(S[0]+dr,S[1]+dc,S[2]+dr,S[3]+dc)
    for i,x in enumerate(c['refs']):
        R=pr(x); got=parse(res[k][i])
        if not (inter(R,S) or inter(R,D)): key='disjoint'
        elif inside(R,S): key='F'
        elif inside(R,D) and not inter(R,S): key='X'
        elif not edge_in(R,S,D): key='U'
        else: key='E'
        ok = got==R
        st[(key,ok)]+=1
        if key=='E' and not ok: ex.append((c['S'],dr,dc,x,res[k][i]))
print(st); print(ex[:15])
