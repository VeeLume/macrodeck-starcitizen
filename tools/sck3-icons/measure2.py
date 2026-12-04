import json, os, sys
from PIL import Image
# The white icons of the SCK3 pack: its folder Icons/SCK3_4-0-1_Icons_byKVT_V2_ffffff_white.
SRC = os.environ["SCK3_ICONS"]
idx = json.load(open("index.json"))
def im(l): return Image.open(os.path.join(SRC, idx[l])).convert("RGBA").crop((0, 0, 288, 288))
def runs(vals):
    out=[];s=None
    for i,v in enumerate(vals+[0]):
        if v>128 and s is None: s=i
        if v<=128 and s is not None: out.append((s,i-1)); s=None
    return out
def col(i,x): return [i.getpixel((x,y))[3] for y in range(288)]
def row(i,y): return [i.getpixel((x,y))[3] for x in range(288)]
a=im('20.13'); print('20.13 col144 runs',runs(col(a,144)),'row144 runs',runs(row(a,144)),'col143',runs(col(a,142)))
for l in ('20.34','20.30','20.29'):
    a=im(l); print(l, idx[l], 'diag runs', runs([a.getpixel((d,d))[3] for d in range(288)]), 'antidiag', runs([a.getpixel((287-d,d))[3] for d in range(288)]))
    print('   row 60', runs(row(a,60)), 'row 40', runs(row(a,40)))
for l in ('1.3','1.4','1.7','1.8','5.26','5.20','5.21','10.23','10.25'):
    a=im(l); print(l, idx[l], 'row144', runs(row(a,144))[:3], runs(row(a,144))[-2:], 'col144', runs(col(a,144))[:2], runs(col(a,144))[-2:])
for l in ('20.33','3.27'):
    a=im(l); print(l,'on: row144 rgba', [a.getpixel((x,144)) for x in (2,5,8,10,12,20,40)])
for l in ('1.5','1.6'):
    a=im(l); print(l,'highlight row144', [a.getpixel((x,144)) for x in range(0,80,4)])
    print('   diag', [a.getpixel((d,d)) for d in range(0,100,6)])
a=im('3.26'); print('3.26 boxed row 110', runs(row(a,110)), 'col 60', runs(col(a,60)))
a=im('4.4'); print('4.4 GEAR boxed', runs(row(a,144)), runs(col(a,144)))
