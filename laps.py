import sys
def runs(path):
    cur=None
    for l in open(path,encoding='utf-8',errors='replace'):
        l=l.strip()
        if l.startswith('#'):
            if cur: yield cur
            cur=(l[2:],[])
        elif l and cur: cur[1].append(l.split())
    if cur: yield cur
for path in sys.argv[1:]:
    print('==',path.split('/')[-1])
    for name,rows in runs(path):
        n=len(rows[0]); kind=['w' if x[0]=='w' else 'u' if x[0]=='u' else 'x' for x in rows[0]]
        v=[[int(x.lstrip('wu')) for x in r] for r in rows if len(r)==n]
        def ratio(rs):
            b=[min(r[i] for r in rs) for i in range(n)]
            u=[b[i] for i in range(n) if kind[i]=='u']; m=sum(u)/len(u)
            j=max((i for i in range(n) if kind[i]=='x'),key=lambda i:b[i]); return b[j]/m, j-0, b, m
        a=[ratio(v[:k]) for k in (5,10,20,60,120,240)]
        b=a[-1][2]; m=a[-1][3]
        xs=[i for i in range(n) if kind[i]=='x']; first=xs[6] if len(xs)>6 else 0
        print(name.replace(chr(92),'/').split('/')[-1][:20].ljust(20),name[:8],len(v),'周', ' '.join('%.2f(%d)'%(x[0],x[1]) for x in a),'| 60 周の最小/ふだん: 無音の頭',' '.join('%.2f'%(b[i]/m) for i in range(first,first+9)),'| 1 周の長さ ms %.1f'%(sum(v[10])/1e6))
