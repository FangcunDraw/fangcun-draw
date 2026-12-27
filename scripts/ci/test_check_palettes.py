"""Self-tests for check_palettes.py. Standard library only."""

import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check_palettes as cp

GOOD_RS = """pub const STYLES: [(&str, &str); 2] = [
    (
        "aiimg.style_photo",
        "Photorealistic.",
    ),
    (
        "aiimg.style_line",
        "Clean lines.",
    ),
];

pub const VECTOR_STYLES: [(&str, &str); 1] = [
    (
        "aiimg.vstyle_flat",
        "Flat fill.",
    ),
];

pub const PALETTES: [(&str, &str, [u32; 3]); 1] = [
    (
        "aiimg.palette_full",
        "Full spectrum.",
        [0xE53935, 0x43A047, 0x1E88E5],
    ),
];
"""

EN = 'aiimg.style_photo = "Photo"\naiimg.style_line = "Lines"\naiimg.vstyle_flat = "Flat"\naiimg.palette_full = "Full"\n'
DE = 'aiimg.style_photo = "Foto"\naiimg.style_line = "Linien"\n'


def write(path, text):
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


class CheckPalettes(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        self.rs = os.path.join(self.dir, "ai_image.rs")
        self.lang = os.path.join(self.dir, "lang")
        os.mkdir(self.lang)
        self.en = os.path.join(self.lang, "en.toml")
        self.de = os.path.join(self.lang, "de.toml")

    def test_good_data_passes(self):
        write(self.rs, GOOD_RS)
        write(self.en, EN)
        write(self.de, DE)
        errs, warns = cp.check(self.rs, self.lang)
        self.assertEqual(errs, [])
        # German only has the styles: the palettes fall back to en.
        self.assertTrue(any("de.toml: missing key aiimg.palette_full" in w for w in warns))

    def test_missing_english_key_is_an_error(self):
        write(self.rs, GOOD_RS)
        write(self.en, 'aiimg.style_photo = "Photo"\n')
        errs, _ = cp.check(self.rs, self.lang)
        self.assertTrue(any("en.toml: missing key aiimg.style_line" in e for e in errs))

    def test_empty_hint_is_an_error(self):
        write(self.rs, GOOD_RS.replace('"Clean lines."', '""'))
        write(self.en, EN)
        errs, _ = cp.check(self.rs, self.lang)
        self.assertTrue(any("empty hint word" in e for e in errs))

    def test_bad_colour_is_an_error(self):
        write(self.rs, GOOD_RS.replace("[0xE53935, 0x43A047, 0x1E88E5]", "[0xE53935, 12, 0x1E88E5]"))
        write(self.en, EN)
        errs, _ = cp.check(self.rs, self.lang)
        self.assertTrue(any("bad colour '12'" in e for e in errs))

    def test_duplicate_key_across_lists_is_an_error(self):
        dup = GOOD_RS.replace('"aiimg.style_line"', '"aiimg.vstyle_flat"')
        write(self.rs, dup)
        write(self.en, EN)
        errs, _ = cp.check(self.rs, self.lang)
        self.assertTrue(any("used by both" in e for e in errs))

    def test_declared_count_mismatch_is_an_error(self):
        write(self.rs, GOOD_RS.replace("[(&str, &str); 2]", "[(&str, &str); 3]"))
        write(self.en, EN)
        errs, _ = cp.check(self.rs, self.lang)
        self.assertTrue(any("declared 3 entries, found 2" in e for e in errs))

    def test_duplicate_key_in_a_language_file_is_an_error(self):
        write(self.rs, GOOD_RS)
        write(self.en, EN)
        write(self.de, DE + 'aiimg.style_photo = "Foto 2"\n')
        errs, _ = cp.check(self.rs, self.lang)
        self.assertTrue(any("duplicate key aiimg.style_photo" in e for e in errs))

    def test_missing_files_report_cleanly(self):
        errs, _ = cp.check(os.path.join(self.dir, "nope.rs"), self.lang)
        self.assertEqual(len(errs), 1)
        self.assertIn("missing file", errs[0])
        write(self.rs, GOOD_RS)
        errs, _ = cp.check(self.rs, os.path.join(self.dir, "nope"))
        self.assertEqual(len(errs), 1)
        self.assertIn("missing folder", errs[0])


if __name__ == "__main__":
    unittest.main()
