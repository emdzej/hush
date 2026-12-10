#!/usr/bin/env python3
"""Frames the Mac window captures for the Mac App Store: the Hush background, a caption on top, the window below.
2880 x 1800, the largest size App Store Connect takes for the Mac (16:10).

    ./take.sh && HUSH_LANG=pl ./take.sh   # target/appstore/mac/<lang>/
    ./frame.py                            # -> screenshots/<locale>/mac-NN-name.png

Needs Pillow (python3 -m venv /tmp/v && /tmp/v/bin/pip install pillow && /tmp/v/bin/python frame.py). The look
is the iPhone one (apps/ios/AppStore/frame.py).
"""
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "ios" / "AppStore"))
from frame import GLOW, SUB, TITLE, fit_font, gradient  # noqa: E402

RAW = HERE.parents[2] / "target" / "appstore" / "mac"
OUT = HERE / "screenshots"
W, H = 2880, 1800
LOCALES = {"en": "en-US", "pl": "pl"}

# Raw capture -> caption (title, subtitle), in App Store order.
SHOTS = [
    ("clips", {"en": ("Copy on your phone. Paste on your Mac.", "⌥⌘V pastes the newest clip from another device"),
               "pl": ("Kopiujesz na telefonie. Wklejasz na Macu.", "⌥⌘V wkleja najnowszy wycinek z innego urządzenia")}),
    ("picker", {"en": ("Your passwords, a keystroke away", "⌥⌘P types the login into the app you are in"),
                "pl": ("Hasła pod jednym skrótem", "⌥⌘P wpisuje login w aplikacji, w której jesteś")}),
    ("password-detail", {"en": ("One-time codes built in", "And AutoFill in Safari and apps"),
                         "pl": ("Kody jednorazowe w zestawie", "I autouzupełnianie w Safari i aplikacjach")}),
    ("devices", {"en": ("No server. No account.", "Wi-Fi, VPN or Bluetooth between your own devices"),
                 "pl": ("Bez serwera. Bez konta.", "Wi-Fi, VPN lub Bluetooth między twoimi urządzeniami")}),
    ("passwords-dark", {"en": ("Buy once. Mac, iPhone and iPad.", "No subscription. Free software under the GNU GPL"),
                        "pl": ("Kupujesz raz. Mac, iPhone i iPad.", "Bez subskrypcji. Wolne oprogramowanie na licencji GNU GPL")}),
]


def frame(src, dst, title, sub):
    shot = Image.open(src).convert("RGBA")
    canvas = gradient(W, H).convert("RGBA")
    draw = ImageDraw.Draw(canvas)
    margin = int(W * 0.06)
    tf = fit_font(draw, title, W - 2 * margin, 120, "Bold")
    sf = fit_font(draw, sub, W - 2 * margin, 64, "Medium")
    y = 90
    draw.text((W / 2, y), title, font=tf, fill=TITLE, anchor="mt")
    y += tf.size * 1.3
    draw.text((W / 2, y), sub, font=sf, fill=SUB, anchor="mt")
    top = int(y + sf.size * 2.0)

    # The window under the caption; a small panel (the picker) is enlarged, but never past 1.8x.
    box_w, box_h = W - 2 * margin, H - top - 70
    scale = min(box_w / shot.width, box_h / shot.height, 1.8)
    sw, sh = int(shot.width * scale), int(shot.height * scale)
    small = shot.resize((sw, sh), Image.LANCZOS)
    x = (W - sw) // 2
    glow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    ImageDraw.Draw(glow).rounded_rectangle((x, top, x + sw, top + sh), 40, fill=GLOW)
    canvas = Image.alpha_composite(canvas, glow.filter(ImageFilter.GaussianBlur(70)))
    canvas.alpha_composite(small, (x, top))
    dst.parent.mkdir(parents=True, exist_ok=True)
    canvas.convert("RGB").save(dst, "PNG")
    print(dst.relative_to(HERE))


if __name__ == "__main__":
    for lang, locale in LOCALES.items():
        for i, (name, caps) in enumerate(SHOTS, 1):
            src = RAW / lang / f"{name}.png"
            if not src.exists():
                raise SystemExit(f"missing {src}: run take.sh first")
            frame(src, OUT / locale / f"mac-{i:02d}-{name}.png", *caps[lang])
