"""Check that the preview workflows pin Rust 1.97.0 and run ``--locked``.

Usage:
  python3 scripts/ci/check_preview_toolchain.py

Exit code 0: all preview workflows satisfy the requirements.
Exit code 1: one or more rules broken.
"""

import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent.parent
PREVIEW_WF = REPO / ".github" / "workflows" / "fangcun-preview.yml"
MACOS_WF = REPO / ".github" / "workflows" / "fangcun-macos.yml"


def check_workflow(path: Path) -> bool:
    text = path.read_text(encoding="utf-8")
    if "dtolnay/rust-toolchain@1.97.0" not in text:
        return False, f"{path.name} does not pin dtolnay/rust-toolchain@1.97.0"
    if "--locked" not in text:
        return False, f"{path.name} does not run cargo build with --locked"
    return True, ""


def main() -> int:
    results = []
    for wf in (PREVIEW_WF, MACOS_WF):
        ok, msg = check_workflow(wf)
        results.append((wf.name, ok, msg))
    failed = [r for r in results if not r[1]]
    if failed:
        for name, ok, msg in failed:
            print(f"FAIL {name}: {msg}", file=sys.stderr)
        return 1
    print("OK: both preview workflows pin Rust 1.97.0 and run --locked")
    return 0


if __name__ == "__main__":
    sys.exit(main())
