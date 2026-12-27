#!/usr/bin/env python3
"""Render and check the fixed panel scenes. See docs/fangcun/e100-panel-regression.md."""

import argparse
import os
import platform
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT = ROOT / "target" / "panel-regression"
SCENES = dict.fromkeys(
    ("ai-create", "ai-remix", "ai-vector", "ai-draw",
     "assistant", "connections", "layers", "properties"), (340, 680)
)
SCENES.update(settings=(1024, 780), welcome=(1024, 680))
PLATFORM = f"{sys.platform}-{platform.machine()}"


def check_png(path, size, since):
    """Check the software canvas's RGBA PNG, including chunk CRCs and scanline count."""
    if path.is_symlink() or not path.is_file():
        raise ValueError("missing screenshot")
    if since is not None and path.stat().st_mtime_ns <= since:
        raise ValueError("stale screenshot (not newer than --since)")
    data = path.read_bytes()
    if not data.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") or len(data) < 45:
        raise ValueError("invalid PNG header")
    actual = struct.unpack_from(">II", data, 16)
    if actual != size:
        raise ValueError(f"expected {size}, got {actual}")
    if data[24:29] != bytes((8, 6, 0, 0, 0)):
        raise ValueError("expected a non-interlaced 8-bit RGBA PNG")
    pos, blocks = 8, []
    while pos + 12 <= len(data):
        length, kind = struct.unpack_from(">I4s", data, pos)
        end = pos + 8 + length
        if end + 4 > len(data) or zlib.crc32(data[pos + 4:end]) != struct.unpack_from(">I", data, end)[0]:
            raise ValueError("truncated or corrupt PNG chunk")
        if kind == b"IDAT":
            blocks.append(data[pos + 8:end])
        if kind == b"IEND":
            if length or end + 4 != len(data):
                raise ValueError("invalid PNG end")
            expected = (4 * size[0] + 1) * size[1]
            stream = zlib.decompressobj()
            pixels = stream.decompress(b"".join(blocks), expected + 1)
            if not stream.eof or len(pixels) != expected:
                raise ValueError("incomplete PNG image data")
            return data
        pos = end + 4
    raise ValueError("missing PNG end")


def collect(directory, since=None):
    images, errors = {}, []
    for scene, (w, h) in SCENES.items():
        for percent in (100, 150):
            name = f"{scene}-{percent}.png"
            size = (w * percent // 100, h * percent // 100)
            try:
                images[name] = check_png(directory / name, size, since)
            except (OSError, ValueError, zlib.error) as err:
                errors.append(f"{name}: {err}")
    if errors:
        raise ValueError("\n".join(errors))
    return images


def render(output):
    # Cargo succeeds even when the filter matches no tests. Never read an
    # earlier run's files, or replace them before validating the full set.
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        env = dict(os.environ, FANGCUN_PANEL_SHOTS=tmp, CARGO_NET_OFFLINE="true")
        subprocess.run(
            ["cargo", "test", "-p", "tracedraw", "--lib", "panel_regression::",
             "--", "--test-threads=1"], cwd=ROOT, env=env, check=True, timeout=1800,
        )
        images = collect(Path(tmp))
        for name in images:
            (Path(tmp) / name).replace(output / name)
        return images


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=os.environ.get("FANGCUN_PANEL_SHOTS") or DEFAULT)
    parser.add_argument("--check-only", action="store_true", help="check an existing render without Cargo")
    parser.add_argument("--since", type=Path, help="file touched immediately before the external render")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--update-baseline", action="store_true", help="accept this set as the local baseline")
    mode.add_argument("--compare", action="store_true", help="flag changed files against this platform's baseline")
    args = parser.parse_args()
    if args.check_only != bool(args.since):
        parser.error("use --check-only and --since FILE together")
    output = args.output.resolve()
    images = collect(output, args.since.stat().st_mtime_ns) if args.check_only else render(output)
    baseline = output / "baseline" / PLATFORM
    if args.update_baseline:
        baseline.mkdir(parents=True, exist_ok=True)
        for name, data in images.items():
            (baseline / name).write_bytes(data)
    report = [f"# Panel screenshots ({PLATFORM})", "", "| Scene | 100% | 150% |", "|---|---|---|"]
    changed = []
    for scene, (w, h) in SCENES.items():
        row = [scene]
        for percent in (100, 150):
            name = f"{scene}-{percent}.png"
            link = f"[{w * percent // 100}×{h * percent // 100}]({name})"
            if args.compare:
                ref = baseline / name
                if not ref.is_file():
                    changed.append(f"{name}: no local baseline")
                    link += " (no baseline)"
                elif ref.read_bytes() != images[name]:
                    changed.append(f"{name}: changed")
                    link += f" ([baseline](baseline/{PLATFORM}/{name}))"
            row.append(link)
        report.append("| " + " | ".join(row) + " |")
    index = output / "index.md"
    index.write_text("\n".join(report) + "\n", encoding="utf-8")
    print(f"{len(images)} screenshots: {index}")
    if changed:
        raise ValueError("\n".join(changed))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        sys.exit(str(exc))
