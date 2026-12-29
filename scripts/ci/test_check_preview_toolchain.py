"""Self-test for check_preview_toolchain.py on the preview workflows.

Usage: python3 scripts/ci/test_check_preview_toolchain.py

The tests assert that both preview workflows pin ``dtolnay/rust-toolchain@1.97.0``
and run ``cargo build ... --locked``.
"""

import os
import sys
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent.parent
PREVIEW_WF = REPO / ".github" / "workflows" / "fangcun-preview.yml"
MACOS_WF = REPO / ".github" / "workflows" / "fangcun-macos.yml"


class PreviewToolchainTest(unittest.TestCase):
    def test_preview_pins_rust_and_locked(self):
        text = PREVIEW_WF.read_text(encoding="utf-8")
        self.assertIn("dtolnay/rust-toolchain@1.97.0", text, "fangcun-preview.yml must pin Rust 1.97.0")
        self.assertIn("--locked", text, "fangcun-preview.yml must run cargo build with --locked")

    def test_macos_pins_rust_and_locked(self):
        text = MACOS_WF.read_text(encoding="utf-8")
        self.assertIn("dtolnay/rust-toolchain@1.97.0", text, "fangcun-macos.yml must pin Rust 1.97.0")
        self.assertIn("--locked", text, "fangcun-macos.yml must run cargo build with --locked")


if __name__ == "__main__":
    unittest.main()
