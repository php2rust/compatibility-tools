"""align.py <checkout> <repo>: name php2rust git dependencies by branch main."""
import re,sys,os,subprocess
root,repo=sys.argv[1:3]
ALIAS={'symfony-rs':'symfony--symfony-rs','compatibility-tools-rs':'compatibility-tools','twig-rs':'twigphp--Twig-rs','doctrine-dbal-rs':'doctrine--dbal-rs','doctrine-orm-rs':'doctrine--orm-rs'}
GIT=re.compile(r'git\s*=\s*"https://(?:www\.)?github\.com/php2rust/([^"/]+?)(?:\.git)?/?"')
def line(l):
    m=GIT.search(l)
    if not m or l.lstrip().startswith('#'): return l
    n=ALIAS.get(m[1].lower(),m[1])
    l=re.sub(r',\s*(rev|branch|tag)\s*=\s*"[^"]*"','',l)
    return GIT.sub(f'git = "https://github.com/php2rust/{n}", branch = "main"',l)
fs=subprocess.run(['git','-C',root,'ls-files','Cargo.toml','*/Cargo.toml'],capture_output=True,text=True).stdout.split()
for f in fs:
    p=os.path.join(root,f); t=open(p,encoding='utf8',newline='').read(); o=t
    ls=t.split('\n'); out=[]; i=0
    while i<len(ls):
        m=re.match(r'\[patch\."https://github\.com/php2rust/([^"]+)"\]',ls[i])
        if m and m[1]!=repo:
            while out and out[-1].startswith('#'): out.pop()
            i+=1
            while i<len(ls) and not ls[i].startswith('['):
                if ls[i].strip()=='' : 
                    i+=1; break
                i+=1
            continue
        out.append(line(ls[i])); i+=1
    t='\n'.join(out)
    if repo=='doctrine--dbal-rs' and f=='Cargo.toml':
        for c in ('mysql','tiberius','oracledb'):
            t=re.sub(rf'(?m)^({c} = \{{) version',rf'\1 path = "vendor/{c}", version',t)
        t=re.sub(r'(?ms)^(?:#[^\n]*\n)*\[patch\.crates-io\]\n.*?(?=^\n|\Z)','',t)
    if t!=o: open(p,'w',encoding='utf8',newline='').write(t); print(repo,f)
