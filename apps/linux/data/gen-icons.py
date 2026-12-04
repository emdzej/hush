"""Regenerate the Linux icons from the mark in scripts/icon.py (needs Pillow).

    python3 apps/linux/data/gen-icons.py

Writes hicolor PNGs and an SVG for the app icon, a symbolic SVG, and the raw ARGB tray pixmaps
that src/tray.rs embeds (the tray cannot be recoloured by the theme through a pixmap, so it is a
neutral grey that reads on light and dark panels; the symbolic SVG is used when the icon is installed).
"""
import os, sys
here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, "..", "..", "..", "scripts"))
import icon
from PIL import Image, ImageDraw

for s in (16, 22, 24, 32, 48, 64, 128, 256, 512):
    d = f"{here}/icons/hicolor/{s}x{s}/apps"; os.makedirs(d, exist_ok=True)
    icon.rounded(s).save(f"{d}/app.hush.linux.png", optimize=True)
d = f"{here}/icons/hicolor/scalable/apps"; os.makedirs(d, exist_ok=True)
open(f"{d}/app.hush.linux.svg", "w").write(icon.svg())

BOX = (222, 212, 834, 788)

def symbolic_svg():
    x0, y0, x1, y1 = BOX
    lines = "".join(f'<line x1="{icon.NODES[a][0]}" y1="{icon.NODES[a][1]}" x2="{icon.NODES[b][0]}" y2="{icon.NODES[b][1]}"/>' for a, b in icon.EDGES)
    dots = "".join(f'<circle cx="{x}" cy="{y}" r="{r * 1.1:.0f}"/>' for x, y, r in icon.NODES)
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x0 - 20} {y0 - 20} {x1 - x0 + 40} {y1 - y0 + 40}">'
            f'<g fill="#bebebe" stroke="#bebebe" stroke-width="34" stroke-linecap="round">{lines}</g><g fill="#bebebe">{dots}</g></svg>\n')

d = f"{here}/icons/hicolor/symbolic/apps"; os.makedirs(d, exist_ok=True)
open(f"{d}/app.hush.linux-symbolic.svg", "w").write(symbolic_svg())

def tray(size, ss=8):
    S = size * ss
    x0, y0, x1, y1 = BOX
    k = S / (y1 - y0 + 40)  # the box is wider than tall; fit by width below
    w = x1 - x0 + 40
    k = S / w
    im = Image.new("L", (S, S), 0)
    dr = ImageDraw.Draw(im)
    ox = (S - w * k) / 2
    oy = (S - (y1 - y0 + 40) * k) / 2
    p = lambda x, y: ((x - x0 + 20) * k + ox, (y - y0 + 20) * k + oy)
    for a, b in icon.EDGES:
        dr.line([p(*icon.NODES[a][:2]), p(*icon.NODES[b][:2])], fill=255, width=round(34 * k))
    for x, y, r in icon.NODES:
        cx, cy = p(x, y); rr = r * 1.1 * k
        dr.ellipse([cx - rr, cy - rr, cx + rr, cy + rr], fill=255)
    return im.resize((size, size), Image.LANCZOS)

for s in (22, 32):
    a = tray(s)
    raw = bytearray()
    for v in a.getdata():
        raw += bytes((v, 0xbe, 0xbe, 0xbe))  # ARGB, network byte order, as StatusNotifierItem wants
    open(f"{here}/tray-{s}.argb", "wb").write(raw)
print("ok")
