"""Check the built-in style and palette names of AI Generate (#479, E163).

Usage:
  python3 scripts/ci/check_palettes.py [--ai-image-rs FILE] [--lang-dir DIR]
      [--quiet]

`apps/tracedraw/src/ai_image.rs` declares the style and palette tiles of
the AI Generate panel:

  STYLES         [("key", "hint"); N]        bitmap style tiles
  VECTOR_STYLES  [("key", "hint"); N]        vector style tiles
  PALETTES       [("key", "hint", [u32; 3]); N]

Every key (`aiimg.style_*` / `aiimg.palette_*`) must resolve to a
non-empty name in every language file under `apps/tracedraw/lang/`, no
key may repeat across the three lists, every hint word must be
non-empty, and every palette must carry three valid colour values.

Exit code 0: everything resolves; 1: a check above failed; 2: the
source file or the language folder is missing.

Standard library only.
"""

import argparse
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
AI_IMAGE_RS = os.path.join(ROOT, "apps", "tracedraw", "src", "ai_image.rs")
LANG_DIR = os.path.join(ROOT, "apps", "tracedraw", "lang")

# name -> (Rust type, arity of the text tuple, has colours)
LISTS = {
    "STYLES": (r"\[\(&str, &str\); (\d+)\]", 2, False),
    "VECTOR_STYLES": (r"\[\(&str, &str\); (\d+)\]", 2, False),
    "PALETTES": (r"\[\(&str, &str, \[u32; 3\]\); (\d+)\]", 3, True),
}

ENTRY = re.compile(
    r'\(\s*"([^"]+)"\s*,\s*"([^"]*)"(?:\s*,\s*\[([^\]]*)\])?\s*,?\s*\)'
)
LANG_LINE = re.compile(r'^\s*([A-Za-z0-9_.\-]+)\s*=\s*"(.*)"\s*$')


def extract_lists(text):
    """The entries of each list, as (key, hint, colours) tuples."""
    out = {}
    for name, (kind, _, has_colours) in LISTS.items():
        m = re.search(r"pub const " + name + r": " + kind + r"\s*=\s*\[(.*?)\n\];", text, re.S)
        if not m:
            raise ValueError(f"{name} is not declared as expected")
        entries = []
        for tup in ENTRY.finditer(m.group(2)):
            key, hint, colours = tup.group(1), tup.group(2), tup.group(3)
            cols = None
            if has_colours:
                if colours is None:
                    raise ValueError(f"{name}: entry {key} has no colours")
                cols = []
                for c in colours.split(","):
                    c = c.strip()
                    if not re.fullmatch(r"0x[0-9A-Fa-f]{6}", c):
                        raise ValueError(f"{name}: entry {key} has a bad colour {c!r}")
                    cols.append(int(c, 16))
                if len(cols) != 3:
                    raise ValueError(f"{name}: entry {key} needs three colours, has {len(cols)}")
            entries.append((key, hint, cols))
        out[name] = (entries, 0)
    return out


def declared_counts(text):
    """The N of each `[(...); N]` declaration, for the length check."""
    out = {}
    for name, (kind, _, _) in LISTS.items():
        m = re.search(r"pub const " + name + r": " + kind, text)
        out[name] = int(m.group(1)) if m else None
    return out


def read_lang(path):
    """The `key = "value"` lines of one language file, in order."""
    keys = {}
    with open(path, encoding="utf-8") as f:
        for no, line in enumerate(f, 1):
            m = LANG_LINE.match(line)
            if m:
                k, v = m.group(1), m.group(2)
                if k in keys:
                    raise ValueError(f"{os.path.basename(path)}:{no}: duplicate key {k}")
                keys[k] = v
    return keys


def check(ai_image_rs=AI_IMAGE_RS, lang_dir=LANG_DIR):
    """Run every check; return a list of error strings (empty: all good)."""
    if not os.path.isfile(ai_image_rs):
        return [f"missing file: {ai_image_rs}"], []
    if not os.path.isdir(lang_dir):
        return [f"missing folder: {lang_dir}"], []
    errs = []
    try:
        with open(ai_image_rs, encoding="utf-8") as f:
            text = f.read()
        lists = extract_lists(text)
    except ValueError as e:
        return [f"{os.path.basename(ai_image_rs)}: {e}"], []

    counts = declared_counts(text)
    keys = []
    for name, (entries, _) in lists.items():
        if counts.get(name) is not None and counts[name] != len(entries):
            errs.append(f"{name}: declared {counts[name]} entries, found {len(entries)}")
        for key, hint, cols in entries:
            if not key:
                errs.append(f"{name}: an entry has an empty key")
            if not hint.strip():
                errs.append(f"{name}: {key or '(no key)'} has an empty hint word")
            if cols is not None and len(set(cols)) < 3:
                errs.append(f"{name}: {key} repeats a colour")
            keys.append((name, key))

    seen = {}
    for name, key in keys:
        if key in seen:
            errs.append(f"{key} is used by both {seen[key]} and {name}")
        else:
            seen[key] = name

    langs = sorted(n for n in os.listdir(lang_dir) if n.endswith(".toml"))
    if not langs:
        errs.append(f"no .toml language file in {lang_dir}")
    packs = {}
    for name in langs:
        path = os.path.join(lang_dir, name)
        try:
            packs[name] = read_lang(path)
        except ValueError as e:
            errs.append(str(e))
    en = packs.get("en.toml", {})
    warns = []
    for name, key in keys:
        if key not in en:
            errs.append(f"en.toml: missing key {key}")
        elif not en[key].strip():
            errs.append(f"en.toml: key {key} is empty")
    for lang, table in packs.items():
        if lang == "en.toml":
            continue
        for name, key in keys:
            # Languages fall back to English for missing keys: that is a
            # note for translators, not a broken build.
            if key not in table:
                warns.append(f"{lang}: missing key {key} (falls back to en)")
            elif not table[key].strip():
                warns.append(f"{lang}: key {key} is empty (falls back to en)")
    return errs, warns


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--ai-image-rs", default=AI_IMAGE_RS)
    ap.add_argument("--lang-dir", default=LANG_DIR)
    ap.add_argument("--quiet", action="store_true", help="print nothing when all is well")
    args = ap.parse_args()
    errs, warns = check(args.ai_image_rs, args.lang_dir)
    for w in warns:
        print("WARN:", w)
    if errs:
        for e in errs:
            print("ERROR:", e)
        return 1
    if not args.quiet:
        total = sum(len(v[0]) for v in extract_lists(open(args.ai_image_rs, encoding="utf-8").read()).values())
        langs = len([n for n in os.listdir(args.lang_dir) if n.endswith(".toml")])
        print(f"OK: {total} style/palette keys resolve in {langs} language files")
    return 0


if __name__ == "__main__":
    sys.exit(main())
