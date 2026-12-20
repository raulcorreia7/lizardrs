#!/usr/bin/env python3
"""Package staged target binaries into a deterministic release archive."""

from __future__ import annotations

import argparse
import gzip
import os
import shutil
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ARCHIVE_FILES = ("LICENSE", "README.md", "CHANGELOG.md", "THIRD_PARTY_NOTICES.md")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True, help="Rust target triple")
    parser.add_argument("--tag", required=True, help="Release tag, for example v0.1.0")
    parser.add_argument("--staged-dir", required=True, help="Directory with bin/ and lib/ artifacts")
    parser.add_argument("--out", required=True, help="Output directory for the archive")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if not args.tag.startswith("v"):
        print(f"error: tag must start with 'v': {args.tag}", file=sys.stderr)
        return 1

    staged = Path(args.staged_dir).resolve()
    is_windows = "windows" in args.target
    exe = ".exe" if is_windows else ""
    lib_name = "lizardrs.lib" if is_windows else "liblizardrs.a"
    required = [
        staged / "bin" / f"lizardrs{exe}",
        staged / "bin" / f"lizardrs-bench{exe}",
        staged / "lib" / lib_name,
    ]
    missing = [str(path) for path in required if not path.is_file()]
    if missing:
        for path in missing:
            print(f"error: missing staged artifact: {path}", file=sys.stderr)
        return 1

    root_name = f"lizardrs-{args.tag}-{args.target}"
    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    suffix = ".zip" if is_windows else ".tar.gz"
    archive_path = out_dir / f"{root_name}{suffix}"
    if archive_path.exists():
        archive_path.unlink()

    with tempfile.TemporaryDirectory(prefix="lizardrs-package-") as temp_name:
        stage_root = Path(temp_name) / root_name
        (stage_root / "bin").mkdir(parents=True)
        (stage_root / "lib").mkdir(parents=True)
        (stage_root / "include").mkdir(parents=True)

        for binary in ("lizardrs", "lizardrs-bench"):
            source = staged / "bin" / f"{binary}{exe}"
            destination = stage_root / "bin" / f"{binary}{exe}"
            shutil.copy2(source, destination)
            destination.chmod(0o755)

        shutil.copy2(staged / "lib" / lib_name, stage_root / "lib" / lib_name)
        (stage_root / "lib" / lib_name).chmod(0o644)
        shutil.copy2(ROOT / "include" / "lizardrs.h", stage_root / "include" / "lizardrs.h")
        (stage_root / "include" / "lizardrs.h").chmod(0o644)

        for name in ARCHIVE_FILES:
            shutil.copy2(ROOT / name, stage_root / name)
            (stage_root / name).chmod(0o644)

        if is_windows:
            write_zip(stage_root, root_name, archive_path)
        else:
            write_tar_gz(stage_root, root_name, archive_path)

    print(archive_path)
    return 0


def write_tar_gz(stage_root: Path, root_name: str, archive_path: Path) -> None:
    epoch = int(os.environ.get("SOURCE_DATE_EPOCH", "0"))

    def add_entry(tar: tarfile.TarFile, path: Path, arcname: str) -> None:
        info = tar.gettarinfo(str(path), arcname=arcname)
        info.uid = 0
        info.gid = 0
        info.uname = ""
        info.gname = ""
        info.mtime = epoch
        if path.is_dir():
            info.mode = 0o755
            tar.addfile(info)
        else:
            info.mode = 0o755 if path.stat().st_mode & 0o111 else 0o644
            with path.open("rb") as handle:
                tar.addfile(info, handle)

    with archive_path.open("wb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as compressed:
            with tarfile.open(fileobj=compressed, mode="w", format=tarfile.PAX_FORMAT) as tar:
                add_entry(tar, stage_root, root_name)
                for dirpath, dirnames, filenames in os.walk(stage_root):
                    dirnames.sort()
                    filenames.sort()
                    current = Path(dirpath)
                    rel = current.relative_to(stage_root)
                    for dirname in dirnames:
                        child = current / dirname
                        add_entry(tar, child, f"{root_name}/{rel / dirname}")
                    for filename in filenames:
                        child = current / filename
                        add_entry(tar, child, f"{root_name}/{rel / filename}")


def write_zip(stage_root: Path, root_name: str, archive_path: Path) -> None:
    with zipfile.ZipFile(archive_path, mode="w", compression=zipfile.ZIP_DEFLATED) as archive:
        for dirpath, dirnames, filenames in os.walk(stage_root):
            dirnames.sort()
            filenames.sort()
            current = Path(dirpath)
            rel = current.relative_to(stage_root)
            for filename in filenames:
                path = current / filename
                arcname = (Path(root_name) / rel / filename).as_posix()
                info = zipfile.ZipInfo(arcname, date_time=(1980, 1, 1, 0, 0, 0))
                info.compress_type = zipfile.ZIP_DEFLATED
                info.create_system = 3
                executable = bool(path.stat().st_mode & 0o111)
                info.external_attr = (0o100755 if executable else 0o100644) << 16
                archive.writestr(info, path.read_bytes())


if __name__ == "__main__":
    raise SystemExit(main())
