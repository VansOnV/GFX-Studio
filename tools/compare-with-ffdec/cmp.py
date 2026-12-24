import sys,os,re,difflib
a,b=sys.argv[1:3]  # ours, ffdec
def norm(t):
    t=t.replace('\r\n','\n')
    t=re.sub(r'(?m)^(\s*loc[0-9a-f]{4}:)\s*\n',r'\1',t)   # join label + instruction
    L=[re.sub(r'\s+',' ',l.strip()) for l in t.split('\n') if l.strip()]
    L=[re.sub(r'^(loc[0-9a-f]{4}:) ',r'\1',l) for l in L]
    return L[:-1] if L and L[-1]=='End' else L
tot=same=0;diffs=[]
for f in sorted(os.listdir(b)):
    if not f.endswith('.pcode'): continue
    tot+=1
    x=norm(open(f'{a}/{f}').read()); y=norm(open(f'{b}/{f}').read())
    if x==y: same+=1
    else: diffs.append((f,x,y))
print(f"{same}/{tot} scripts identical (ignoring indentation/label line breaks)")
for f,x,y in diffs[:int(sys.argv[3]) if len(sys.argv)>3 else 5]:
    print('---',f)
    for l in list(difflib.unified_diff(x,y,'ours','ffdec',lineterm='',n=0))[:14]: print(l[:200])
