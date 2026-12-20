#!/usr/bin/env python3
"""Validate release metadata consistency for lizardrs."""

from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NPM_PLATFORM_DEPS = (
    "@lizardrs/linux-x64",
    "@lizardrs/linux-arm64",
    "@lizardrs/darwin-x64",
    "@lizardrs/darwin-arm64",
    "@lizardrs/win32-x64",
)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", help="Release tag to validate (for example v0.1.0)")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    errors: list[str] = []

    cargo_path = ROOT / "Cargo.toml"
    cargo = tomllib.loads(cargo_path.read_text(encoding="utf-8"))
    package = cargo.get("package", {})
    version = package.get("version")
    if not isinstance(version, str) or not re.fullmatch(r"\d+\.\d+\.\d+", version):
        errors.append(f"Cargo.toml package.version is not semantic: {version!r}")
        version = ""

    for field in ("description", "license", "repository", "documentation", "readme"):
        if not package.get(field):
            errors.append(f"Cargo.toml package.{field} is missing")

    for name in ("LICENSE", "README.md", "CHANGELOG.md", "docs/INSTALL.md", "docs/RELEASING.md"):
        if not (ROOT / name).is_file():
            errors.append(f"missing required file: {name}")

    changelog = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
    if version and not re.search(rf"^## \[{re.escape(version)}\]", changelog, re.MULTILINE):
        errors.append(f"CHANGELOG.md has no '## [{version}]' heading")

    npm_path = ROOT / "npm" / "lizardrs" / "package.json"
    npm = json.loads(npm_path.read_text(encoding="utf-8"))
    if npm.get("name") != "lizardrs":
        errors.append(f"npm package name must be 'lizardrs', got {npm.get('name')!r}")
    if npm.get("version") != version:
        errors.append(f"npm package version {npm.get('version')!r} does not match Cargo {version!r}")
    optional = npm.get("optionalDependencies", {})
    for dep in NPM_PLATFORM_DEPS:
        if optional.get(dep) != version:
            errors.append(f"npm optionalDependencies[{dep!r}] must be {version!r}, got {optional.get(dep)!r}")
    if set(optional) != set(NPM_PLATFORM_DEPS):
        errors.append(
            "npm optionalDependencies must contain exactly: " + ", ".join(NPM_PLATFORM_DEPS)
        )

    if args.tag is not None:
        if not args.tag.startswith("v"):
            errors.append(f"release tag must start with 'v', got {args.tag!r}")
        elif args.tag[1:] != version:
            errors.append(f"release tag {args.tag!r} does not match Cargo version {version!r}")

    if errors:
        for error in errors:
            print(f"error: {error}", file=sys.stderr)
        return 1

    tag_note = f", tag {args.tag}" if args.tag else ""
    print(f"release metadata ok: lizardrs {version}{tag_note}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
