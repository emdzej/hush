import sys
from PIL import Image
icon = Image.open(sys.argv[1]).convert("RGB")
hero = Image.open(sys.argv[2]).convert("RGB")
def hx(p): return "#%02x%02x%02x" % p
# coordinates in original pixels (displayed * 1.06)
pts = {"tile top-left": (700,420), "tile mid": (1000,700), "tile bottom-left": (480,1500),
       "tile bottom-right": (1500,1560), "padlock body": (1020,1250), "keyhole amber": (1022,1175),
       "bg gray corner": (60,60)}
for k,(x,y) in pts.items(): print(k, hx(icon.getpixel((x,y))))
for k,(x,y) in {"hero left": (200,600),"hero top-right": (3000,100),"hero mid": (1500,700),"hero amber": (2740,1005)}.items():
    print(k, hx(hero.getpixel((x,y))))
# find tile bounding box: pixels distinct from the gray bg
bg = icon.getpixel((60,60)); import itertools
W,H = icon.size
def far(p): return sum(abs(a-b) for a,b in zip(p,bg))>60
xs=[x for x in range(0,W,4) if far(icon.getpixel((x,H//2)))]
ys=[y for y in range(0,H,4) if far(icon.getpixel((W//2,y)))]
print("tile x", min(xs), max(xs), "y", min(ys), max(ys))
