import json,re,collections,sys
cases=json.load(open('cases.json'))
res=collections.defaultdict(dict)
for l in open('out2.txt'):
    k,i,f=l.rstrip('\n').split('|',2); res[int(k)][int(i)]=f
def p(a):
    m=re.fullmatch(r'([A-Z]+)(\d+)',a); return int(m[2]), ord(m[1])-64
def parse(f):
    m=re.fullmatch(r'=SUM\((.*)\)',f); x=m[1]
    if x=='#REF!': return 'REF'
    a,_,b=x.partition(':'); b=b or a
    (r1,c1),(r2,c2)=p(a),p(b); return (r1,c1,r2,c2)
def inside(R,B): return B[0]<=R[0] and B[1]<=R[1] and R[2]<=B[2] and R[3]<=B[3]
def inter(R,B): return not (R[2]<B[0] or B[2]<R[0] or R[3]<B[1] or B[3]<R[1])
cat=collections.Counter(); odd=[]
for k,c in enumerate(cases):
    S=tuple(c['s']); dr,dc=c['dr'],c['dc']; D=(S[0]+dr,S[1]+dc,S[2]+dr,S[3]+dc)
    for i,R in enumerate(c['rr']):
        R=tuple(R); got=parse(res[k][i])
        if inside(R,S): exp=(R[0]+dr,R[1]+dc,R[2]+dr,R[3]+dc); key='inS'
        elif inside(R,D) : exp='REF'; key='inD\\S' if not inter(R,S) else 'inD,meetsS'
        else: exp=R; key='partial' if (inter(R,S) or inter(R,D)) else 'disjoint'
        ok= got==exp
        cat[(key,ok)]+=1
        if not ok: odd.append((k,S,dr,dc,R,got,key))
for x in sorted(cat.items()): print(x)
json.dump(odd,open('odd.json','w'))
for o in odd[:60]: print(o)
