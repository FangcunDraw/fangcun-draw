"""Add the Chinese menu fonts to the standalone web-site ZIP, not the full site."""

import argparse
import json
import shutil
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile, is_zipfile

# Pinned inputs in web/fonts.txt, named by web/font_folder.py. Never copy
# arbitrary paths from the index, or advertise files left on Pages.
UI_FONTS = {
    "Noto Sans SC": ("NotoSansSC-VF.ttf", "licences/notosanssc.txt"),
    "Noto Sans TC": ("NotoSansTC-VF.ttf", "licences/notosanstc.txt"),
}


def available(font, notice):
    """A single failed download must not suppress the other language."""
    try:
        if (not font.is_file() or font.is_symlink() or not notice.is_file()
                or notice.is_symlink() or notice.parent.is_symlink()):
            return False
        with font.open("rb") as stream:
            return stream.read(4) == b"\x00\x01\x00\x00" and bool(notice.read_bytes().strip())
    except OSError:
        return False


def add_fonts(folder, archive):
    """Return the unavailable families. The published font folder stays intact."""
    manifest = folder / "fonts.json"
    if folder.is_symlink() or manifest.is_symlink() or archive.is_symlink() or not is_zipfile(archive):
        raise ValueError("expected a local font folder and an existing web-site ZIP")
    index = json.loads(manifest.read_text(encoding="utf-8"))
    if not isinstance(index, dict):
        raise ValueError("expected a font family index")
    included = {}
    missing = []
    for family, (name, licence) in UI_FONTS.items():
        if index.get(family) != [name] or not available(folder / name, folder / licence):
            missing.append(family)
            continue
        included[family] = [name]

    if not included:
        return missing

    # Append to a copy without recompressing the WebAssembly. Replace the
    # original only after the new ZIP has closed successfully.
    with TemporaryDirectory(dir=archive.parent, prefix=".web-site-") as tmp:
        staged = Path(tmp) / archive.name
        shutil.copyfile(archive, staged)
        with ZipFile(staged, "a", compression=ZIP_DEFLATED, compresslevel=1) as bundle:
            if any(path.startswith("fonts/") for path in bundle.namelist()):
                raise ValueError("web-site already has a font folder")
            for family in included:
                for path in UI_FONTS[family]:
                    bundle.write(folder / path, "fonts/" + path)
            bundle.writestr("fonts/fonts.json", json.dumps(included, sort_keys=True) + "\n")
        staged.replace(archive)
    return missing


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    for family in add_fonts(args.folder, args.archive):
        print(f"::warning::web-site lacks {family}. Check the pinned font, index and licence.")


if __name__ == "__main__":
    main()
