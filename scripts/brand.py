"""Build brand assets from the generated candidates. Usage: brand.py <icon.png> <hero.png> <outdir> <site-public>"""
import sys
from PIL import Image, ImageDraw
icon_src, hero_src, out, pub = sys.argv[1:5]

src = Image.open(icon_src).convert("RGB")
# The generated tile sits on a grey backdrop with a shadow; crop to the tile itself.
tile = src.crop((362, 362, 1686, 1686))
S = 1024
tile = tile.resize((S, S), Image.LANCZOS)

# Rounded-square alpha mask (supersampled), trimmed a few px to drop the grey fringe.
def mask(size, radius, inset=0, ss=4):
    m = Image.new("L", (size*ss, size*ss), 0)
    ImageDraw.Draw(m).rounded_rectangle((inset*ss, inset*ss, (size-inset)*ss-1, (size-inset)*ss-1), radius*ss, fill=255)
    return m.resize((size, size), Image.LANCZOS)

icon = tile.copy(); icon.putalpha(mask(S, int(S*0.225), inset=5))
icon.save(f"{out}/icon-1024.png", optimize=True)
icon.resize((512, 512), Image.LANCZOS).save(f"{pub}/icon-512.png", optimize=True)
icon.resize((192, 192), Image.LANCZOS).save(f"{pub}/icon-192.png", optimize=True)
icon.resize((32, 32), Image.LANCZOS).save(f"{pub}/favicon-32.png", optimize=True)

# iOS applies its own mask: ship a full-bleed square, no transparency.
full = tile.crop((40, 40, S-40, S-40)).resize((180, 180), Image.LANCZOS)
full.save(f"{pub}/apple-touch-icon.png", optimize=True)

hero = Image.open(hero_src).convert("RGB")
hero.resize((2400, round(2400*hero.height/hero.width)), Image.LANCZOS).save(f"{pub}/hero.webp", quality=82, method=6)

# Open Graph card: devices region of the hero, 1200x630.
og = hero.crop((1250, 0, 1250+1918, 1007)).resize((1200, 630), Image.LANCZOS)
og.save(f"{pub}/og.png", optimize=True)
print("ok")

# Light hero (optional 5th arg): same treatment as the dark one.
if len(sys.argv) > 5:
    lh = Image.open(sys.argv[5]).convert("RGB")
    lh.resize((2400, round(2400*lh.height/lh.width)), Image.LANCZOS).save(f"{pub}/hero-light.webp", quality=82, method=6)
    print("light ok")
