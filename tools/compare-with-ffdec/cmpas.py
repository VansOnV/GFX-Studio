import sys,os,re,difflib
a,b=sys.argv[1:3]
def norm(t):
    t=t.replace('\r\n','\n')
    return [re.sub(r'\s+',' ',l.strip()) for l in t.split('\n') if l.strip()]
tot=same=0;diffs=[]
for f in sorted(os.listdir(b)):
    if not f.endswith('.as'): continue
    tot+=1
    x=norm(open(f'{a}/{f}').read()); y=norm(open(f'{b}/{f}').read())
    if x==y: same+=1
    else: diffs.append((f,x,y))
print(f"{same}/{tot} identical decompiled scripts")
for f,x,y in diffs[:int(sys.argv[3])]:
    print('---',f,len(x),len(y))
    for l in list(difflib.unified_diff(x,y,'ours','ffdec',lineterm='',n=0))[:12]: print(l[:160])
