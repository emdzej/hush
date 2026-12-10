#!/usr/bin/env python3
"""Frames the simulator screenshots for the App Store: the Hush background, a caption on top, the screenshot
below with rounded corners. Sizes stay those of the captures, the ones App Store Connect asks for: iPhone 6.9"
1320x2868 and iPad 13" 2064x2752.

    STORE=1 HUSH_LANG=en ../screenshots/take.sh "iPhone 18 Pro Max"      (and pl, and "iPad Pro 13-inch (M5)")
    ./frame.py          # target/appstore/<simulator>/<lang>/ -> screenshots/<locale>/{iphone,ipad}-NN-name.png

Needs Pillow (python3 -m venv /tmp/v && /tmp/v/bin/pip install pillow && /tmp/v/bin/python frame.py).
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = Path(__file__).resolve().parent
RAW = HERE.parents[2] / "target" / "appstore"
OUT = HERE / "screenshots"
FONT = "/System/Library/Fonts/SFNS.ttf"
DEVICES = {"iPhone 18 Pro Max": "iphone", "iPad Pro 13-inch (M5)": "ipad"}
LOCALES = {"en": "en-US", "pl": "pl"}

# Raw capture -> caption (title, subtitle), in App Store order.
SHOTS = [
    ("ios-clips", {"en": ("Copy here. Paste there.", "Your clipboard on all your devices"),
                   "pl": ("Kopiuj tu. Wklej tam.", "Twój schowek na wszystkich urządzeniach")}),
    ("ios-passwords", {"en": ("Passwords, without the cloud", "Logins, API keys and Wi-Fi, on your devices only"),
                       "pl": ("Hasła bez chmury", "Loginy, klucze API i Wi-Fi, tylko na twoich urządzeniach")}),
    ("ios-password-detail", {"en": ("One-time codes built in", "And AutoFill in Safari and apps"),
                             "pl": ("Kody jednorazowe w zestawie", "I autouzupełnianie w Safari i aplikacjach")}),
    ("ios-join-code", {"en": ("Pair with a six-digit code", "You approve it on your other device"),
                       "pl": ("Parowanie sześciocyfrowym kodem", "Zatwierdzasz je na innym swoim urządzeniu")}),
    ("ios-devices", {"en": ("No server. No account.", "Wi-Fi, VPN or Bluetooth between your own devices"),
                     "pl": ("Bez serwera. Bez konta.", "Wi-Fi, VPN lub Bluetooth między twoimi urządzeniami")}),
    ("ios-passwords-dark", {"en": ("Buy once. No subscription.", "Free software under the GNU GPL"),
                            "pl": ("Kupujesz raz. Bez subskrypcji.", "Wolne oprogramowanie na licencji GNU GPL")}),
]

TOP = (40, 46, 84)       # site navy
BOTTOM = (14, 17, 38)
TITLE = (255, 255, 255)
SUB = (255, 176, 92)     # the logo's amber
GLOW = (255, 150, 60, 90)


def font(size, weight):
    f = ImageFont.truetype(FONT, size)
    f.set_variation_by_name(weight)
    return f


def fit_font(draw, text, max_w, size, weight):
    while size > 20:
        f = font(size, weight)
        if draw.textlength(text, font=f) <= max_w:
            return f
        size -= 4
    return font(size, weight)


def gradient(w, h):
    col = Image.new("RGB", (1, h))
    for y in range(h):
        t = y / (h - 1)
        col.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(TOP, BOTTOM)))
    return col.resize((w, h))


def rounded(img, radius):
    mask = Image.new("L", img.size, 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, *img.size), radius, fill=255)
    out = img.convert("RGBA")
    out.putalpha(mask)
    return out


def frame(src, dst, title, sub, ipad):
    shot = Image.open(src).convert("RGB")
    w, h = shot.size
    canvas = gradient(w, h).convert("RGBA")
    draw = ImageDraw.Draw(canvas)
    margin = int(w * 0.07)
    tf = fit_font(draw, title, w - 2 * margin, int(w * (0.06 if ipad else 0.082)), "Bold")
    sf = fit_font(draw, sub, w - 2 * margin, int(w * (0.032 if ipad else 0.045)), "Medium")
    y = int(h * (0.045 if ipad else 0.055))
    draw.text((w / 2, y), title, font=tf, fill=TITLE, anchor="mt")
    y += tf.size * 1.25
    draw.text((w / 2, y), sub, font=sf, fill=SUB, anchor="mt")
    top = int(y + sf.size * 2.2)

    # The screenshot under the caption, bleeding off the bottom.
    scale = min((w - 2 * margin) / w, (h - top + h * 0.06) / h)
    sw, sh = int(w * scale), int(h * scale)
    small = rounded(shot.resize((sw, sh), Image.LANCZOS), int(sw * (0.04 if ipad else 0.11)))
    x = (w - sw) // 2
    glow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    ImageDraw.Draw(glow).rounded_rectangle((x, top, x + sw, top + sh), int(sw * 0.08), fill=GLOW)
    canvas = Image.alpha_composite(canvas, glow.filter(ImageFilter.GaussianBlur(int(w * 0.03))))
    canvas.alpha_composite(small, (x, top))
    dst.parent.mkdir(parents=True, exist_ok=True)
    canvas.convert("RGB").save(dst, "PNG")
    print(dst.relative_to(HERE))


if __name__ == "__main__":
    for sim, dev in DEVICES.items():
        for lang, locale in LOCALES.items():
            for i, (name, caps) in enumerate(SHOTS, 1):
                src = RAW / sim / lang / f"{name}.png"
                if not src.exists():
                    raise SystemExit(f"missing {src}: take the screenshots first")
                frame(src, OUT / locale / f"{dev}-{i:02d}-{name.removeprefix('ios-')}.png", *caps[lang], dev == "ipad")
