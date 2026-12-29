"""Validate release inputs before any artifact is built or published."""

import argparse
import os
from pathlib import Path
import re
import tomllib

ROOT = Path(__file__).resolve().parents[2]
NUMBER = r"(?:0|[1-9][0-9]*)"
VERSION = re.compile(rf"{NUMBER}\.{NUMBER}\.{NUMBER}(?:-(?:alpha|beta|rc|preview)\.{NUMBER})?")


def channel(version, tag, preview=None):
    if not VERSION.fullmatch(version):
        raise ValueError("Unsupported workspace version")
    if preview is not None:
        if preview and preview != version:
            raise ValueError("Preview version must match workspace.package.version")
        if "-" not in version:
            raise ValueError("Preview builds require a prerelease workspace version")
        return "preview"
    if not tag:
        return "development"
    if tag != "v" + version:
        raise ValueError("Release tag must be v followed by workspace.package.version")
    return "preview" if "-" in version else "stable"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--preview", action="store_true")
    args = parser.parse_args()
    with (ROOT / "Cargo.toml").open("rb") as manifest:
        version = tomllib.load(manifest)["workspace"]["package"]["version"]
    preview = os.environ.get("PREVIEW_VERSION", "") if args.preview else None
    try:
        kind = channel(version, os.environ.get("RELEASE_TAG", ""), preview)
    except ValueError as exc:
        parser.error(str(exc))
    print(f"Workspace {version} ({kind})")
    if "GITHUB_OUTPUT" in os.environ:
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            print(f"channel={kind}", file=output)
            print(f"version={version}", file=output)


if __name__ == "__main__":
    main()
