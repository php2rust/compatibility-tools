import subprocess,re,sys,os,json,collections
from concurrent.futures import ThreadPoolExecutor
M=sys.argv[1]
def g(r,*a): return subprocess.run(['git','-C',f'{M}/{r}.git',*a],capture_output=True,text=True,encoding='utf8').stdout
alias={'symfony-rs':'symfony--symfony-rs','compatibility-tools-rs':'compatibility-tools','twig-rs':'twigphp--Twig-rs','doctrine-dbal-rs':'doctrine--dbal-rs','doctrine-orm-rs':'doctrine--orm-rs'}
repos=[f[:-4] for f in os.listdir(M)]
def load(r):
    fs=[f for f in g(r,'ls-tree','-r','--name-only','main').splitlines() if f.endswith('Cargo.toml')]
    dep=collections.defaultdict(set); patch=[]; other=set()
    for f in fs:
        sec=''
        for l in g(r,'show','main:'+f).splitlines():
            if l.lstrip().startswith('#'): continue
            m=re.match(r'\s*\[+([^\]]+)\]+\s*(#.*)?$',l)
            if m: sec=m[1]; 
            if m and sec.startswith('patch'): patch.append((f,sec))
            m=re.search(r'git\s*=\s*"([^"]+)"',l)
            if m:
                u=re.sub(r'\.git$','',m[1]); n=u.split('/')[-1]
                if 'php2rust/' not in u: other.add(u); continue
                if not sec.startswith('patch'): dep[alias.get(n.lower(),n)].add((n,(re.search(r'(?:rev|tag|branch)\s*=\s*"([^"]+)"',l) or [0,'NONE'])[1][:8]))
    lock='Cargo.lock' in g(r,'ls-tree','--name-only','main').split()
    return r,len(fs),dep,patch,other,lock
with ThreadPoolExecutor(12) as ex: D={x[0]:x for x in ex.map(load,repos)}
G={r:set(D[r][2])&set(repos) for r in repos}
idx={};low={};st=[];out=[]
def sc(v):
    idx[v]=low[v]=len(idx); st.append(v)
    for w in G[v]:
        if w not in idx: sc(w); low[v]=min(low[v],low[w])
        elif w in st: low[v]=min(low[v],idx[w])
    if low[v]==idx[v]:
        c=[]
        while True:
            w=st.pop(); c.append(w)
            if w==v: break
        out.append(c)
sys.setrecursionlimit(9999)
for r in repos:
    if r not in idx: sc(r)
for c in out:
    print('GROUP',len(c) if len(c)>1 else '')
    for r in c:
        _,n,dep,patch,other,lock=D[r]
        print(' ',r,'manifests',n,'lock',lock,'deps',len(dep),'missing',sorted(set(dep)-set(repos)),'multirev',{k:sorted({x[1] for x in v}) for k,v in dep.items() if len({x[1] for x in v})>1})
        for p in patch: print('      patch',*p)
        if other: print('      other git',other)
