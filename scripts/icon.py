"""Draw the Hush mark: a small, uneven mesh of four devices, each linked to every other, one lit amber.

Every line joins two nodes (a complete graph on four nodes) and the layout is deliberately off-balance.

Usage (Python with Pillow): icon.py preview <out.png>      one 1024 px icon to look at
       icon.py all <repo-root>        write every platform's icon and the site's
"""
import sys
from PIL import Image, ImageDraw, ImageFilter

NAVY_TOP, NAVY_BOTTOM = (0x2b, 0x2f, 0x6b), (0x0d, 0x13, 0x30)
CREAM, AMBER = (0xf1, 0xec, 0xe3), (0xf6, 0xa9, 0x35)

# Mark geometry on a 1000-unit square (the full-bleed tile). (x, y, radius); last node is amber.
NODES = [(344, 278, 66), (748, 382, 50), (288, 668, 54), (676, 702, 86)]
EDGES = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
LINE = 20


def tile(size, ss=4):
    """The full-bleed square: gradient, glow, lines and nodes."""
    S = size * ss
    k = S / 1000
    img = Image.new("RGB", (S, S))
    top, bot = NAVY_TOP, NAVY_BOTTOM
    grad = ImageDraw.Draw(img)
    for y in range(S):  # diagonal-ish: mostly vertical with a lean, cheap and smooth enough
        t = y / (S - 1)
        grad.line([(0, y), (S, y)], fill=tuple(round(a + (b - a) * t) for a, b in zip(top, bot)))

    # Soft amber glow behind the lit node.
    ax, ay, ar = NODES[-1]
    glow = Image.new("L", (S, S), 0)
    ImageDraw.Draw(glow).ellipse([(ax - ar * 2.6) * k, (ay - ar * 2.6) * k, (ax + ar * 2.6) * k, (ay + ar * 2.6) * k], fill=70)
    glow = glow.filter(ImageFilter.GaussianBlur(ar * 1.6 * k))
    img = Image.composite(Image.new("RGB", (S, S), (0x8a, 0x5c, 0x3a)), img, glow)

    d = ImageDraw.Draw(img, "RGBA")
    for a, b in EDGES:
        (x1, y1, _), (x2, y2, _) = NODES[a], NODES[b]
        d.line([(x1 * k, y1 * k), (x2 * k, y2 * k)], fill=CREAM + (215,), width=round(LINE * k))
    for i, (x, y, r) in enumerate(NODES):
        d.ellipse([(x - r) * k, (y - r) * k, (x + r) * k, (y + r) * k], fill=AMBER if i == len(NODES) - 1 else CREAM)
    return img.resize((size, size), Image.LANCZOS)


def mark_layers(size, ss=4):
    """The mark alone on transparent canvases, for Icon Composer: (glow, lines, nodes)."""
    S = size * ss
    k = S / 1000
    ax, ay, ar = NODES[-1]
    glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    a = Image.new("L", (S, S), 0)
    ImageDraw.Draw(a).ellipse([(ax - ar * 2.6) * k, (ay - ar * 2.6) * k, (ax + ar * 2.6) * k, (ay + ar * 2.6) * k], fill=70)
    glow = Image.merge("RGBA", (*Image.new("RGB", (S, S), (0x8a, 0x5c, 0x3a)).split(), a.filter(ImageFilter.GaussianBlur(ar * 1.6 * k))))
    lines = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(lines)
    for e1, e2 in EDGES:
        (x1, y1, _), (x2, y2, _) = NODES[e1], NODES[e2]
        d.line([(x1 * k, y1 * k), (x2 * k, y2 * k)], fill=CREAM + (215,), width=round(LINE * k))
    nodes = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(nodes)
    for i, (x, y, r) in enumerate(NODES):
        d.ellipse([(x - r) * k, (y - r) * k, (x + r) * k, (y + r) * k], fill=AMBER if i == len(NODES) - 1 else CREAM)
    return tuple(l.resize((size, size), Image.LANCZOS) for l in (glow, lines, nodes))


def icon_document(path):
    """An Icon Composer document (.icon): gradient fill plus the mark's layers. macOS 26+ draws it in the system
    shape (no grey frame); Xcode renders the older formats from it for earlier systems."""
    import json, os, shutil
    shutil.rmtree(path, ignore_errors=True)
    os.makedirs(f"{path}/Assets")
    names = ("glow", "lines", "nodes")
    for n, layer in zip(names, mark_layers(1024)):
        layer.save(f"{path}/Assets/{n}.png", optimize=True)
    srgb = lambda c: "srgb:" + ",".join(f"{v / 255:.5f}" for v in c) + ",1.00000"
    doc = {
        "fill": {"linear-gradient": [srgb(NAVY_TOP), srgb(NAVY_BOTTOM)]},
        "groups": [{
            "layers": [{"image-name": f"{n}.png", "name": n} for n in reversed(names)],
            "shadow": {"kind": "neutral", "opacity": 0.5},
            "translucency": {"enabled": False, "value": 0.5},
        }],
        "supported-platforms": {"squares": "shared"},
    }
    json.dump(doc, open(f"{path}/icon.json", "w"), indent=2)


def rounded(size, inset_frac=0.0):
    """The tile inside a rounded square with transparent corners (macOS, Windows, web)."""
    ss = 4
    inner = round(size * (1 - 2 * inset_frac))
    t = tile(inner)
    m = Image.new("L", (inner * ss, inner * ss), 0)
    ImageDraw.Draw(m).rounded_rectangle((0, 0, inner * ss - 1, inner * ss - 1), round(inner * 0.225 * ss), fill=255)
    t.putalpha(m.resize((inner, inner), Image.LANCZOS))
    out = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    off = (size - inner) // 2
    out.paste(t, (off, off), t)
    return out


def svg(rounded_bg=True):
    """The same mark as SVG for the site (logo and favicon)."""
    lines = "".join(
        f'<line x1="{NODES[a][0]}" y1="{NODES[a][1]}" x2="{NODES[b][0]}" y2="{NODES[b][1]}"/>' for a, b in EDGES
    )
    circles = "".join(
        f'<circle cx="{x}" cy="{y}" r="{r}" fill="{"#f6a935" if i == len(NODES) - 1 else "#f1ece3"}"/>'
        for i, (x, y, r) in enumerate(NODES)
    )
    bg = (
        '<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2b2f6b"/>'
        '<stop offset="1" stop-color="#0d1330"/></linearGradient></defs>'
        '<rect width="1000" height="1000" rx="225" fill="url(#g)"/>'
        if rounded_bg else ""
    )
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 1000">{bg}'
        f'<g stroke="#f1ece3" stroke-opacity=".85" stroke-width="{LINE}" stroke-linecap="round">{lines}</g>{circles}</svg>\n'
    )


def mark_svg(ink):
    """The bare mark, no tile, for the site header: `ink` for lines and plain nodes, amber for ours."""
    xs = [x for x, _, r in NODES for x in (x - r, x + r)]
    ys = [y for _, y, r in NODES for y in (y - r, y + r)]
    pad = 12
    box = f"{min(xs) - pad} {min(ys) - pad} {max(xs) - min(xs) + 2 * pad} {max(ys) - min(ys) + 2 * pad}"
    lines = "".join(
        f'<line x1="{NODES[a][0]}" y1="{NODES[a][1]}" x2="{NODES[b][0]}" y2="{NODES[b][1]}"/>' for a, b in EDGES
    )
    circles = "".join(
        f'<circle cx="{x}" cy="{y}" r="{r}" fill="{"#f6a935" if i == len(NODES) - 1 else ink}"/>'
        for i, (x, y, r) in enumerate(NODES)
    )
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box}">'
        f'<g stroke="{ink}" stroke-opacity=".8" stroke-width="{LINE * 1.4:.0f}" stroke-linecap="round">{lines}</g>{circles}</svg>\n'
    )


if __name__ == "__main__":
    mode, target = sys.argv[1], sys.argv[2]
    if mode == "preview":
        rounded(1024, 0.0).save(target)
        sys.exit()
    root = target
    # macOS: Apple's grid puts the tile at ~80% of the canvas.
    rounded(1024, 0.098).save(f"{root}/assets/brand/icon-1024.png", optimize=True)
    # iOS masks the icon itself: full bleed, no transparency.
    tile(1024).save(f"{root}/apps/ios/Hush/Assets.xcassets/AppIcon.appiconset/icon-1024.png", optimize=True)
    rounded(512).save(f"{root}/apps/ios/Hush/Assets.xcassets/AppIconPreview.imageset/icon.png", optimize=True)
    # macOS app icon (apps/macos/project.yml): an Icon Composer document, so macOS 26+ draws it in the system shape
    # instead of boxing a pre-rounded picture in a grey frame. Xcode renders the older formats from it.
    import json, os, shutil
    shutil.rmtree(f"{root}/apps/macos/App/Assets.xcassets/AppIcon.appiconset", ignore_errors=True)
    icon_document(f"{root}/apps/macos/App/AppIcon.icon")
    json.dump({"info": {"version": 1, "author": "xcode"}}, open(f"{root}/apps/macos/App/Assets.xcassets/Contents.json", "w"), indent=2)
    rounded(256).save(f"{root}/apps/windows/app/assets/icon.png", optimize=True)
    pub = f"{root}/site/public"
    rounded(512).save(f"{pub}/icon-512.png", optimize=True)
    rounded(192).save(f"{pub}/icon-192.png", optimize=True)
    rounded(32).save(f"{pub}/favicon-32.png", optimize=True)
    tile(180).save(f"{pub}/apple-touch-icon.png", optimize=True)
    open(f"{pub}/favicon.svg", "w").write(svg())
    open(f"{pub}/logo.svg", "w").write(mark_svg("#1b1f5e"))
    open(f"{pub}/logo-dark.svg", "w").write(mark_svg("#f1ece3"))
    # Watermarks: the same mark in one colour, the site fades it with CSS opacity.
    open(f"{pub}/mesh-light.svg", "w").write(mark_svg("#2b2f6b").replace("#f6a935", "#4a52b0"))
    open(f"{pub}/mesh-dark.svg", "w").write(mark_svg("#f1ece3").replace("#f6a935", "#f6a935"))
    print("ok")
