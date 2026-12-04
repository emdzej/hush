#!/usr/bin/env python3
"""Write Slint's translation files from i18n/<lang>-ui.json (English -> translation) and check them against the
@tr("...") strings in app/ui/*.slint. Run after changing the UI text:  python3 apps/windows/i18n/po.py"""
import glob, json, os, re, sys

here = os.path.dirname(os.path.abspath(__file__))
app = os.path.join(here, "..", "app")
keys = set()
for f in glob.glob(os.path.join(app, "ui", "*.slint")):
    keys |= {m.group(1) for m in re.finditer(r'@tr\("((?:[^"\\]|\\.)*)"', open(f).read())}
bad = 0
for src in glob.glob(os.path.join(here, "*-ui.json")):
    lang = os.path.basename(src)[:-len("-ui.json")]
    table = json.load(open(src))
    for k in sorted(keys - set(table)): print(f"{lang}: no translation for {k!r}"); bad += 1
    esc = lambda s: s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")
    out = os.path.join(app, "i18n", lang, "LC_MESSAGES")
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, "hush-win.po"), "w") as po:
        po.write('msgid ""\nmsgstr ""\n"Content-Type: text/plain; charset=UTF-8\\n"\n"Language: %s\\n"\n\n' % lang)
        for k in sorted(keys & set(table)):
            po.write(f'msgid "{esc(k)}"\nmsgstr "{esc(table[k])}"\n\n')
    print(f"{lang}: {len(keys & set(table))} strings")
sys.exit(1 if bad else 0)
