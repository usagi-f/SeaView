import sys,collections
phases=[l.split() for l in open(sys.argv[2])]
ph=[(int(t),n) for t,n in phases]
rows=[l.split() for l in open(sys.argv[1])]
by=collections.defaultdict(list)
for t,n,m,ms in rows:
    t=int(t); cur=None
    for a,b in ph:
        if t>=a: cur=b
    if cur and cur!='-': by[(cur,n,m)].append(float(ms))
frames=collections.defaultdict(list)
for t,n,m,ms in rows:
    if n in ('canvas','panel') and m=='0xf':
        cur=None
        for a,b in ph:
            if int(t)>=a: cur=b
        frames[(cur,n)].append(int(t))
order=[b for a,b in ph if b!='-']
for p in dict.fromkeys(order):
    print("RES ==",p)
    for n in ('canvas','panel'):
        f=frames[(p,n)]
        if len(f)>1: print("RES   FRAMES %s %d, longest gap %d ms"%(n,len(f),max(b-a for a,b in zip(f,f[1:]))))
    items=[(k,v) for k,v in by.items() if k[0]==p]
    items.sort(key=lambda kv:-sum(kv[1]))
    for (q,n,m),v in items[:5]:
        v.sort(); print("RES   %-7s %-7s n=%-5d total=%-8.0f p50=%-6.1f p95=%-6.1f max=%-6.1f >16ms=%d"%(n,m,len(v),sum(v),v[len(v)//2],v[int(len(v)*.95)],v[-1],sum(x>16 for x in v)))
