"""Offline regression checks for the release and preview workflows."""

import sys
import unittest

sys.dont_write_bytecode = True
from release_channel import ROOT, channel

WORKFLOWS = ROOT / ".github" / "workflows"


class ReleaseChannel(unittest.TestCase):
    def test_installer_and_web_links_follow_the_update_feed(self):
        repo = "https://github.com/FangcunDraw/fangcun-draw"
        setup = (ROOT / "packaging/windows/tracedraw.iss").read_text(encoding="utf8")
        for key, suffix in (("Publisher", ""), ("Support", "/issues"), ("Updates", "/releases")):
            self.assertIn(f"App{key}URL={repo}{suffix}", setup.splitlines())
        self.assertIn("VersionInfoProductTextVersion={#Version}", setup)
        self.assertIn("VersionInfoVersion={#NumericVersion}", setup)
        page = (ROOT / "web/index.html").read_text(encoding="utf8")
        for suffix in ("", "/issues", "/releases"):
            self.assertIn(f'href="{repo}{suffix}"', page)

    def test_only_exact_stable_tag_is_stable(self):
        self.assertEqual(channel("1.0.0", "v1.0.0"), "stable")
        self.assertEqual(channel("1.0.0", ""), "development")
        for version in ("1.0.0-beta.1", "1.0.0-rc.2", "0.2.1-preview.1"):
            with self.subTest(version=version):
                self.assertEqual(channel(version, "v" + version), "preview")
                self.assertEqual(channel(version, "", version), "preview")
                self.assertEqual(channel(version, "", ""), "preview")
                self.assertEqual(channel(version, ""), "development")

    def test_reject_mismatch_or_invalid_version(self):
        for tag in ("v", "1.0.0", "v1.0.1", "v1.0.0-rc.1", "v1.0.0\nchannel=stable"):
            with self.assertRaises(ValueError):
                channel("1.0.0", tag)
        for version in ("1.0", "01.0.0", "1.0.0-rc", "1.0.0+build", "1.0.0\n"):
            with self.assertRaises(ValueError):
                channel(version, "v" + version)
        with self.assertRaises(ValueError):
            channel("1.0.0-beta.1", "v1.0.0")
        with self.assertRaises(ValueError):
            channel("1.0.0-beta.1", "", "1.0.0-rc.1")
        with self.assertRaises(ValueError):
            channel("1.0.0", "", "")

    def test_publishing_gates(self):
        build = (WORKFLOWS / "build.yml").read_text(encoding="utf8")
        self.assertIn("python3 scripts/ci/release_channel.py", build)
        self.assertIn("needs: [test, app-test, build, web, android, flatpak]", build)
        self.assertIn("prerelease: ${{ needs.test.outputs.channel != 'stable' }}", build)
        self.assertIn("make_latest: ${{ needs.test.outputs.channel == 'stable' && 'true' || 'false' }}", build)
        for job in ("store", "chocolatey"):
            self.assertIn(f"  {job}:\n    if: needs.release.outputs.channel == 'stable'", build)
        self.assertIn("Flathub manifest\n        if: needs.test.outputs.channel == 'stable'", build)
        preview = (WORKFLOWS / "fangcun-preview.yml").read_text(encoding="utf8")
        self.assertIn("prerelease: true", preview)
        self.assertIn("make_latest: 'false'", preview)
        self.assertNotIn("gh release delete", preview)
        for name in ("fangcun-preview.yml", "fangcun-macos.yml"):
            self.assertIn("release_channel.py --preview", (WORKFLOWS / name).read_text(encoding="utf8"))


if __name__ == "__main__":
    unittest.main()
