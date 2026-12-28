#!/usr/bin/env python3
"""Audit explicit egui click sizes in Rust. See docs/fangcun/e181-touch-targets.md."""

import argparse
import collections
import math
from pathlib import Path
import re
import sys

SRC = Path("apps/tracedraw/src")
DEFAULT = [SRC / "ui", SRC / "touch_bars.rs"]
# Keep line numbers, but do not scan examples in comments or strings.
SKIP = re.compile(
    r'//[^\n]*|/\*|\b[bc]?r(#*)".*?"\1|"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\\n])\'',
    re.S,
)
TEST = re.compile(r"#\[\s*(?:cfg\(\s*test\s*\)|test)\s*\][^{;]*[{;]")
CALL = re.compile(
    r"\.(allocate_exact_size|allocate_response|allocate_at_least|allocate_painter|"
    r"interact|allocate_rect|add_sized|min_size)\s*\(|\b(hot)\s*\("
)
CLICK = re.compile(r"\bSense::click(?:_and_drag)?\s*\(\s*\)")
BUTTON = re.compile(r"\b(?:Button|Ib)::\w+\s*\(")
NUMBER = r"\d[\d_]*(?:\.[\d_]*)?(?:f32)?"
CONSTANT = re.compile(r"^(?:pub )?const (\w+):\s*f32\s*=\s*(" + NUMBER + r")\s*;", re.M)
UNKNOWN = (None, None)


def mask(source):
    """Blank comments (including nested blocks), literals and test-only items."""
    chars = list(source)

    def blank(start, end):
        chars[start:end] = re.sub(r"[^\n]+", lambda m: " " * len(m[0]), source[start:end])

    offset = 0
    while True:
        match = SKIP.search(source, offset)
        if not match:
            break
        offset = match.end()
        if match.group() == "/*":
            depth = 1
            for token in re.compile(r"/\*|\*/").finditer(source, offset):
                depth += 1 if token.group() == "/*" else -1
                if not depth:
                    offset = token.end()
                    break
        blank(match.start(), offset)
    code = "".join(chars)
    for match in TEST.finditer(code):
        end = match.end()
        if code[end - 1] == "{":
            depth = 1
            for token in re.compile(r"[{}]").finditer(code, end):
                depth += 1 if token.group() == "{" else -1
                if not depth:
                    end = token.end()
                    break
        blank(match.start(), end)
    return "".join(chars)


def arguments(text, start, whole=False):
    """Split at top-level commas after an opening '(' or '['."""
    args = []
    depth = 0
    for i in range(start, len(text)):
        char = text[i]
        if not depth and char in ",)]":
            value = text[start:i].strip()
            if value:
                args.append(value)
            if char != ",":
                return [] if whole and i + 1 != len(text) else args
            start = i + 1
        elif char in "([{":
            depth += 1
        elif char in ")]}":
            depth -= 1
    return []


def number(expr, constants):
    if re.fullmatch(NUMBER, expr):
        return float(expr.replace("_", "").replace("f32", ""))
    if expr in constants:
        return constants[expr]
    match = re.fullmatch(r"(\w+)\s*([-+])\s*(" + NUMBER + ")", expr)
    if match and match[1] in constants:
        return constants[match[1]] + (1 if match[2] == "+" else -1) * number(match[3], {})
    return None


def dimensions(expr, constants):
    match = re.fullmatch(r"(?:egui::)?(vec2|Vec2::new|Vec2::splat)\s*\((.*)\)", expr, re.S)
    if match:
        axes = arguments(expr, match.start(2), whole=True)
        if match[1] == "Vec2::splat":
            axes *= 2
    elif expr.startswith("[") and expr.endswith("]"):
        axes = arguments(expr, 1, whole=True)
    else:
        return UNKNOWN
    return tuple(number(axis, constants) for axis in axes) if len(axes) == 2 else UNKNOWN


def rect_size(expr, code, pos):
    # Only follow the immediately preceding immutable binding, never guess
    # which of two rectangles called "rect" was used in a different scope.
    if re.fullmatch(r"\w+", expr):
        end = code.rfind(";", 0, pos)
        if end < 0 or "{" in code[end:pos] or "}" in code[end:pos]:
            return ""
        previous = code[max(code.rfind(c, 0, end) for c in ";{}") + 1:end].strip()
        binding = re.fullmatch(r"let\s+" + expr + r"\s*=\s*(.*)", previous, re.S)
        if binding:
            expr = binding[1]
        else:
            space = re.fullmatch(
                r"let\s*\(\s*\w+\s*,\s*" + expr + r"\s*\)\s*=\s*\w+\.allocate_space\((.*)\)",
                previous, re.S,
            )
            return space[1].strip().rstrip(",") if space else ""
    rect = re.fullmatch(r"(?:egui::)?Rect::from_(?:min|center)_size\s*\((.*)\)", expr, re.S)
    if rect:
        args = arguments(expr, rect.start(1), whole=True)
        if len(args) == 2:
            return args[1]
    return ""


def scan(source, filename, minimum=32):
    """Yield one result per source site, not per on-screen instance."""
    code = mask(source)
    constants = {name: number(value, {}) for name, value in CONSTANT.findall(code)}
    for call in CALL.finditer(code):
        name = call[1] or call[2]
        args = arguments(code, call.end())
        if not args:
            continue
        size = args[0]
        if name == "hot":
            # objects_docker::hot uses its fourth argument as both edges of
            # the square passed to ui.interact, not the painted icon size.
            if filename != "objects_docker.rs" or len(args) != 5 or args[0] != "ui":
                continue
            size = "Vec2::splat(" + args[3] + ")"
        elif name in ("add_sized", "min_size"):
            if name == "add_sized":
                widget = args[1] if len(args) == 2 else ""
            else:
                widget = code[code.rfind(";", 0, call.start()) + 1:call.start()]
            if not BUTTON.search(widget):
                continue
        else:
            count = 3 if name == "interact" else 2
            if len(args) != count or not CLICK.search(args[-1]):
                continue
            if name in ("interact", "allocate_rect"):
                size = rect_size(size, code, call.start())
        axes = dimensions(size, constants)
        if name in ("add_sized", "min_size", "allocate_response", "allocate_at_least", "allocate_painter"):
            status = "layout"
        elif any(axis is not None and axis < minimum for axis in axes):
            status = "small"
        elif None in axes:
            status = "dynamic"
        else:
            status = "ok"
        yield code.count("\n", 0, call.start()) + 1, name, axes, status


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", type=Path, nargs="*", default=DEFAULT, help="Rust files or folders")
    parser.add_argument("--minimum", type=float, default=32, help="logical points on each axis")
    parser.add_argument("--show-review", action="store_true", help="also list dynamic and layout sites")
    parser.add_argument("--report-only", action="store_true", help="do not fail on small targets")
    args = parser.parse_args(argv)
    if not math.isfinite(args.minimum) or args.minimum <= 0:
        parser.error("--minimum must be finite and positive")
    counts = collections.Counter()
    files = set()
    try:
        for path in args.paths:
            paths = list(path.rglob("*.rs")) if path.is_dir() else [path]
            if not paths or (path.suffix != ".rs" and not path.is_dir()):
                parser.error(f"no Rust sources: {path}")
            files.update(paths)
        for path in sorted(files):
            source = path.read_text(encoding="utf-8")
            for line, name, axes, status in scan(source, path.name, args.minimum):
                counts[status] += 1
                if status == "small" or (args.show_review and status in ("dynamic", "layout")):
                    size = " x ".join("?" if n is None else f"{n:.10g}" for n in axes)
                    print(f"{path}:{line}: {status} {name} {size} pt")
    except (OSError, UnicodeError) as error:
        print(error, file=sys.stderr)
        return 2
    print(f"Minimum {args.minimum:.10g} pt, {len(files)} files: " + ", ".join(
        f"{kind}={counts[kind]}" for kind in ("small", "dynamic", "layout", "ok")
    ))
    return 1 if counts["small"] and not args.report_only else 0


if __name__ == "__main__":
    sys.exit(main())
