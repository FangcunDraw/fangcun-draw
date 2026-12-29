"""Exercise the web ZIP with synthetic font files, without a network or a build."""

import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from add_web_ui_fonts import add_fonts
from check_web_workflow import BUILD, WEB, job_block


class WebWorkflowTest(unittest.TestCase):
    def test_both_workflows_add_fonts_before_uploading_the_zip(self):
        for path in (BUILD, WEB):
            with self.subTest(workflow=path.name):
                web = job_block(path.read_text(encoding="utf-8"), "web")
                command = "python3 scripts/ci/add_web_ui_fonts.py site/fonts dist/tracedraw-*-web.zip"
                self.assertEqual(web.count(command), 1)
                self.assertLess(web.index("-web.zip"), web.index(command))
                self.assertLess(web.index("web/font_folder.py web/fonts.txt site/fonts"), web.index(command))
                self.assertLess(web.index(command), web.index("name: web-site"))


class WebUiFontsTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name) / "site" / "fonts"
        (self.folder / "licences").mkdir(parents=True)
        self.index = {}
        for code in ("SC", "TC", "JP"):
            name = f"NotoSans{code}-VF.ttf"
            self.index[f"Noto Sans {code}"] = [name]
            (self.folder / name).write_bytes(b"\x00\x01\x00\x00" + code.encode())
            (self.folder / f"licences/notosans{code.lower()}.txt").write_bytes(code.encode())
        (self.folder / "catalog.json").write_bytes(b"{}")
        self.archive = Path(tmp.name) / "web.zip"
        self.pages = {"index.html": b"page", "lang/zh-CN.toml": b"translation"}
        with ZipFile(self.archive, "w") as z:
            for name, data in self.pages.items():
                z.writestr(name, data)

    def source(self):
        return {p.relative_to(self.folder).as_posix(): p.read_bytes()
                for p in self.folder.rglob("*") if p.is_file()}

    def check_fonts(self, *kept):
        (self.folder / "fonts.json").write_text(json.dumps(self.index), encoding="utf-8")
        source = self.source()
        original = self.archive.read_bytes()
        skipped = add_fonts(self.folder, self.archive)
        self.assertIsInstance(skipped, list)
        self.assertCountEqual(skipped, [f"Noto Sans {c}" for c in ("SC", "TC") if c not in kept])
        self.assertEqual(self.source(), source)
        if not kept:
            self.assertEqual(self.archive.read_bytes(), original)
            return
        expected = self.pages.copy()
        index = {}
        for code in kept:
            name = f"NotoSans{code}-VF.ttf"
            index[f"Noto Sans {code}"] = [name]
            for path in (name, f"licences/notosans{code.lower()}.txt"):
                expected[f"fonts/{path}"] = source[path]
        with ZipFile(self.archive) as z:
            files = [entry.filename for entry in z.infolist() if not entry.is_dir()]
            self.assertCountEqual(files, [*expected, "fonts/fonts.json"])
            self.assertEqual(json.loads(z.read("fonts/fonts.json")), index)
            for name, data in expected.items():
                self.assertEqual(z.read(name), data)

    def test_only_chinese_families_and_their_licences_are_added_once(self):
        self.check_fonts("SC", "TC")
        self.check_rejected()

    def test_missing_licence(self):
        (self.folder / "licences/notosanssc.txt").unlink()
        self.check_fonts("TC")

    def test_missing_font(self):
        (self.folder / "NotoSansSC-VF.ttf").unlink()
        self.check_fonts("TC")

    def test_empty_font(self):
        (self.folder / "NotoSansTC-VF.ttf").write_bytes(b"")
        self.check_fonts("SC")

    def test_non_font_response(self):
        (self.folder / "NotoSansTC-VF.ttf").write_bytes(b"<html>Unavailable</html>")
        self.check_fonts("SC")

    def test_failed_index_write_keeps_the_original_archive(self):
        (self.folder / "fonts.json").write_text(json.dumps(self.index), encoding="utf-8")
        original = self.archive.read_bytes()
        with patch.object(ZipFile, "writestr", side_effect=OSError("no space")):
            with self.assertRaises(OSError):
                add_fonts(self.folder, self.archive)
        self.assertEqual(self.archive.read_bytes(), original)
        self.assertEqual(set(self.archive.parent.iterdir()), {self.folder.parent, self.archive})

    def test_empty_licence(self):
        (self.folder / "licences/notosanstc.txt").write_bytes(b"")
        self.check_fonts("SC")

    def test_unlisted_family(self):
        del self.index["Noto Sans SC"]
        self.check_fonts("TC")

    def test_wrong_family_file(self):
        self.index["Noto Sans SC"] = ["NotoSansJP-VF.ttf"]
        self.check_fonts("TC")

    def test_manifest_listing_an_extra_file(self):
        self.index["Noto Sans TC"].append("NotoSansJP-VF.ttf")
        self.check_fonts("SC")

    def test_path_to_an_existing_font_is_not_a_filename(self):
        self.index["Noto Sans TC"] = ["../fonts/NotoSansTC-VF.ttf"]
        self.check_fonts("SC")

    def test_no_usable_family_leaves_the_zip_unchanged(self):
        (self.folder / "NotoSansSC-VF.ttf").unlink()
        (self.folder / "licences/notosanstc.txt").unlink()
        self.check_fonts()

    def check_rejected(self):
        original = self.archive.read_bytes()
        with self.assertRaises(ValueError):
            add_fonts(self.folder, self.archive)
        self.assertEqual(self.archive.read_bytes(), original)

    def test_rejects_an_existing_font_directory_even_without_an_index(self):
        (self.folder / "fonts.json").write_text(json.dumps(self.index), encoding="utf-8")
        with ZipFile(self.archive, "a") as z:
            z.writestr("fonts/other.ttf", b"existing")
        self.check_rejected()


if __name__ == "__main__":
    unittest.main()
