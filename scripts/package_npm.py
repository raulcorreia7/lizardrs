#!/usr/bin/env python3
"""Stage the lizardrs npm metapackage and its platform binary packages."""

from __future__ import annotations

import argparse
import json
import shutil
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO_URL = "https://github.com/raulcorreia7/lizardrs"
TARGETS = (
    ("x86_64-unknown-linux-gnu", "linux", "x64", False),
    ("aarch64-unknown-linux-gnu", "linux", "arm64", False),
    ("x86_64-apple-darwin", "darwin", "x64", False),
    ("aarch64-apple-darwin", "darwin", "arm64", False),
    ("x86_64-pc-windows-msvc", "win32", "x64", True),
)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True, help="npm version without leading v")
    parser.add_argument("--tag", required=True, help="Release tag, for example v0.1.0")
    parser.add_argument("--artifacts", required=True, help="Directory containing release archives")
    parser.add_argument("--out", required=True, help="Output directory for staged npm packages")
    return parser.parse_args()


def extract(archive: Path, destination: Path) -> None:
    destination_resolved = destination.resolve()
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as bundle:
            for member in bundle.infolist():
                target = (destination / member.filename).resolve()
                if target != destination_resolved and destination_resolved not in target.parents:
                    raise RuntimeError(f"unsafe zip path: {member.filename}")
            bundle.extractall(destination)
        return
    with tarfile.open(archive, "r:*") as bundle:
        for member in bundle.getmembers():
            target = (destination / member.name).resolve()
            if target != destination_resolved and destination_resolved not in target.parents:
                raise RuntimeError(f"unsafe tar path: {member.name}")
        bundle.extractall(destination)


def main() -> int:
    args = parse_args()
    if not args.tag.startswith("v"):
        print(f"error: tag must start with 'v': {args.tag}", file=sys.stderr)
        return 1
    if args.tag[1:] != args.version:
        print(
            f"error: tag {args.tag!r} does not match version {args.version!r}",
            file=sys.stderr,
        )
        return 1

    artifacts = Path(args.artifacts).resolve()
    out_dir = Path(args.out).resolve()
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True)

    publish_order: list[str] = []

    with tempfile.TemporaryDirectory(prefix="lizardrs-npm-") as temp_name:
        temp = Path(temp_name)
        for target, platform, arch, is_windows in TARGETS:
            suffix = ".zip" if is_windows else ".tar.gz"
            archive_name = f"lizardrs-{args.tag}-{target}{suffix}"
            archive = artifacts / archive_name
            if not archive.is_file():
                print(f"error: missing release archive: {archive}", file=sys.stderr)
                return 1
            extract_dir = temp / f"{platform}-{arch}"
            extract_dir.mkdir()
            extract(archive, extract_dir)
            root = extract_dir / f"lizardrs-{args.tag}-{target}"
            exe = ".exe" if is_windows else ""
            sources = {
                f"lizardrs{exe}": root / "bin" / f"lizardrs{exe}",
                f"lizardrs-bench{exe}": root / "bin" / f"lizardrs-bench{exe}",
            }
            for source in sources.values():
                if not source.is_file():
                    print(f"error: archive is missing binary: {source}", file=sys.stderr)
                    return 1

            relative = f"@lizardrs/{platform}-{arch}"
            package_dir = out_dir / relative
            (package_dir / "bin").mkdir(parents=True)
            for name, source in sources.items():
                destination = package_dir / "bin" / name
                shutil.copy2(source, destination)
                destination.chmod(0o755)
            shutil.copy2(ROOT / "LICENSE", package_dir / "LICENSE")
            package_json = {
                "name": f"@lizardrs/{platform}-{arch}",
                "version": args.version,
                "description": f"Prebuilt lizardrs binaries for {platform} {arch}",
                "license": "MIT AND LicenseRef-MITNC-1.0",
                "author": "Raúl Correia",
                "repository": {"type": "git", "url": f"{REPO_URL}.git"},
                "homepage": f"{REPO_URL}#readme",
                "engines": {"node": ">=18"},
                "os": [platform],
                "cpu": [arch],
                "files": ["bin/", "LICENSE"],
            }
            (package_dir / "package.json").write_text(
                json.dumps(package_json, indent=2) + "\n", encoding="utf-8"
            )
            publish_order.append(relative)

    root_package = out_dir / "lizardrs"
    shutil.copytree(ROOT / "npm" / "lizardrs", root_package)
    package_json_path = root_package / "package.json"
    package_json = json.loads(package_json_path.read_text(encoding="utf-8"))
    package_json["version"] = args.version
    package_json["optionalDependencies"] = {
        f"@lizardrs/{platform}-{arch}": args.version
        for _, platform, arch, _ in TARGETS
    }
    package_json_path.write_text(json.dumps(package_json, indent=2) + "\n", encoding="utf-8")
    for name in ("README.md", "LICENSE", "CHANGELOG.md", "THIRD_PARTY_NOTICES.md"):
        shutil.copy2(ROOT / name, root_package / name)
    publish_order.append("lizardrs")
    (out_dir / "packages.txt").write_text("\n".join(publish_order) + "\n", encoding="utf-8")

    print(f"staged {len(publish_order)} npm packages in {out_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
