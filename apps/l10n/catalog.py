#!/usr/bin/env python3
"""Build Localizable.xcstrings from the keys the Swift compiler extracted and the translations in l10n/<lang>.json.

    xcodebuild ... SWIFT_EMIT_LOC_STRINGS=YES build      # writes *.stringsdata under the derived data
    l10n/catalog.py <derived-data> <out.xcstrings>

Keys without a translation are reported, and kept so they fall back to English. Plural forms live under
"__plurals__" (CLDR categories: Polish uses one / few / many / other).
"""
import glob, json, os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
LANGS = [os.path.splitext(f)[0] for f in sorted(os.listdir(HERE)) if f.endswith('.json')]
# Format-only or brand strings: nothing to translate.
VERBATIM = lambda k: not any(c.isalpha() for c in k.replace('%lld', '').replace('%llu', '').replace('%@', '').replace('%u', '')) \
    or k.startswith('⌥') or k in {'Hush', '100.64.0.7:4433', 'OK', 'host:port'}

def keys(dd):
    out = {}
    for f in sorted(glob.glob(dd + '/**/*.stringsdata', recursive=True)):
        for table, entries in json.load(open(f)).get('tables', {}).items():
            for e in entries:
                out.setdefault(e['key'], (e.get('comment'), e.get('value')))
    return out

SPEC = re.compile(r'%(?:\d+\$)?(lld|llu|ld|lu|u|d|@|f)')

def specs(s): return sorted(SPEC.findall(s))

def unit(v): return {'stringUnit': {'state': 'translated', 'value': v}}

def main(dd, out):
    ks = keys(dd)
    tr = {l: json.load(open(os.path.join(HERE, l + '.json'))) for l in LANGS}
    strings, missing = {}, []
    for k in sorted(ks, key=str.lower):
        if VERBATIM(k):
            strings[k] = {'shouldTranslate': False}; continue
        locs = {}
        for l, t in tr.items():
            pl = t.get('__plurals__', {}).get(k)
            if pl:
                arg = pl.get('arg')
                for lang, forms in pl.items():
                    if lang == 'arg': continue
                    for cat, v in forms.items():
                        if specs(v) != specs(k): missing.append((lang, f'{k!r} [{cat}]: format specifiers differ in {v!r}'))
                    locs[lang] = {'variations': {'plural': {cat: unit(v) for cat, v in forms.items()}}}
            elif k in t:
                locs[l] = unit(t[k])
                if specs(t[k]) != specs(k): missing.append((l, f'{k!r}: format specifiers differ in {t[k]!r}'))
            else:
                missing.append((l, k))
        comment, value = ks[k]
        if value and value != k: locs.setdefault('en', unit(value))   # a key with its own default value
        entry = {'localizations': locs} if locs else {}
        if comment: entry['comment'] = comment
        strings[k] = entry
    json.dump({'sourceLanguage': 'en', 'strings': strings, 'version': '1.0'}, open(out, 'w'),
              ensure_ascii=False, indent=2, sort_keys=True)
    print(f'{out}: {len(strings)} keys')
    for l, k in missing: print(f'  missing {l}: {k!r}')
    return 1 if missing else 0

if __name__ == '__main__':
    sys.exit(main(sys.argv[1], sys.argv[2]))
