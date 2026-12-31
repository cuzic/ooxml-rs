import random, json
random.seed(43)
def col(c): return chr(64+c)
cases=[]
for i in range(120):
    h=random.randint(1,3); w=random.randint(1,3)
    r1=random.randint(1,6); c1=random.randint(1,6)
    while True:
        dr=random.randint(-3,4); dc=random.choice([0,0,random.randint(-3,3)])
        if (dr,dc)!=(0,0) and r1+dr>=1 and c1+dc>=1: break
    refs=[]
    for a in range(1,8):
        refs.append(f"{col(a)}:{col(a)}"); refs.append(f"{a}:{a}")
        b=a+random.randint(1,3); refs.append(f"{col(a)}:{col(b)}"); refs.append(f"{a}:{b}")
    cases.append(dict(S=f"{col(c1)}{r1}:{col(c1+w-1)}{r1+h-1}",D=f"{col(c1+dc)}{r1+dr}",s=[r1,c1,r1+h-1,c1+w-1],dr=dr,dc=dc,refs=refs))
json.dump(cases,open('cases3.json','w'))
open('cases3.txt','w').write(''.join(f"{k};{c['S']};{c['D']};{','.join(c['refs'])}\n" for k,c in enumerate(cases)))
