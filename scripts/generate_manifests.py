#!/usr/bin/env python3
"""Generate Homebrew, Scoop, and AUR manifests from release archives."""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO_URL = "https://github.com/raulcorreia7/lizardrs"
RELEASE_BASE = f"{REPO_URL}/releases/download"
TARGET_ARCHIVES = {
    "linux_x64": ("x86_64-unknown-linux-gnu", "tar.gz"),
    "linux_arm64": ("aarch64-unknown-linux-gnu", "tar.gz"),
    "darwin_x64": ("x86_64-apple-darwin", "tar.gz"),
    "darwin_arm64": ("aarch64-apple-darwin", "tar.gz"),
    "windows_x64": ("x86_64-pc-windows-msvc", "zip"),
}


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--artifacts", required=True)
    parser.add_argument("--out", required=True)
    return parser.parse_args()


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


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
    hashes: dict[str, str] = {}
    urls: dict[str, str] = {}
    for key, (target, extension) in TARGET_ARCHIVES.items():
        name = f"lizardrs-{args.tag}-{target}.{extension}"
        path = artifacts / name
        if not path.is_file():
            print(f"error: missing release archive: {path}", file=sys.stderr)
            return 1
        hashes[key] = sha256(path)
        urls[key] = f"{RELEASE_BASE}/{args.tag}/{name}"

    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)

    formula = f"""class Lizardrs < Formula
  desc "Zero-dependency Rust code complexity analyzer compatible with lizard"
  homepage "{REPO_URL}"
  version "{args.version}"
  license "MIT AND LicenseRef-MITNC-1.0"

  on_macos do
    on_arm do
      url "{urls["darwin_arm64"]}"
      sha256 "{hashes["darwin_arm64"]}"
    end
    on_intel do
      url "{urls["darwin_x64"]}"
      sha256 "{hashes["darwin_x64"]}"
    end
  end

  on_linux do
    on_arm do
      url "{urls["linux_arm64"]}"
      sha256 "{hashes["linux_arm64"]}"
    end
    on_intel do
      url "{urls["linux_x64"]}"
      sha256 "{hashes["linux_x64"]}"
    end
  end

  def install
    bin.install "bin/lizardrs", "bin/lizardrs-bench"
    lib.install "lib/liblizardrs.a"
    include.install "include/lizardrs.h"
  end

  test do
    assert_match "1.26.2", shell_output("#{{bin}}/lizardrs --version")
  end
end
"""
    (out_dir / "lizardrs.rb").write_text(formula, encoding="utf-8")

    windows_extract_dir = f"lizardrs-{args.tag}-x86_64-pc-windows-msvc"
    scoop = {
        "version": args.version,
        "description": "Zero-dependency Rust code complexity analyzer compatible with lizard 1.26.2",
        "homepage": REPO_URL,
        "license": "MIT AND LicenseRef-MITNC-1.0",
        "architecture": {
            "64bit": {
                "url": urls["windows_x64"],
                "hash": hashes["windows_x64"],
                "extract_dir": windows_extract_dir,
            }
        },
        "bin": [
            ["bin\\lizardrs.exe", "lizardrs"],
            ["bin\\lizardrs-bench.exe", "lizardrs-bench"],
        ],
        "checkver": "github",
        "autoupdate": {
            "architecture": {
                "64bit": {
                    "url": f"{RELEASE_BASE}/v$version/lizardrs-v$version-x86_64-pc-windows-msvc.zip"
                }
            }
        },
    }
    (out_dir / "lizardrs.json").write_text(
        json.dumps(scoop, indent=2) + "\n", encoding="utf-8"
    )

    x64_name = f"lizardrs-{args.tag}-x86_64-unknown-linux-gnu.tar.gz"
    arm64_name = f"lizardrs-{args.tag}-aarch64-unknown-linux-gnu.tar.gz"
    pkgbuild = f"""# Maintainer: lizardrs contributors
pkgname=lizardrs
pkgver={args.version}
pkgrel=1
pkgdesc="Zero-dependency Rust code complexity analyzer compatible with lizard"
arch=('x86_64' 'aarch64')
url="{REPO_URL}"
license=('MIT AND LicenseRef-MITNC-1.0')
provides=('lizardrs')
conflicts=('lizardrs')
source_x86_64=("{x64_name}::{urls["linux_x64"]}")
sha256sums_x86_64=('{hashes["linux_x64"]}')
source_aarch64=("{arm64_name}::{urls["linux_arm64"]}")
sha256sums_aarch64=('{hashes["linux_arm64"]}')

package() {{
  case "$CARCH" in
    x86_64) _target='x86_64-unknown-linux-gnu' ;;
    aarch64) _target='aarch64-unknown-linux-gnu' ;;
    *) echo "Unsupported architecture: $CARCH" >&2; exit 1 ;;
  esac
  local _root="${{srcdir}}/lizardrs-{args.tag}-${{_target}}"
  install -Dm755 "${{_root}}/bin/lizardrs" "${{pkgdir}}/usr/bin/lizardrs"
  install -Dm755 "${{_root}}/bin/lizardrs-bench" "${{pkgdir}}/usr/bin/lizardrs-bench"
  install -Dm644 "${{_root}}/lib/liblizardrs.a" "${{pkgdir}}/usr/lib/liblizardrs.a"
  install -Dm644 "${{_root}}/include/lizardrs.h" "${{pkgdir}}/usr/include/lizardrs.h"
  install -Dm644 "${{_root}}/LICENSE" "${{pkgdir}}/usr/share/licenses/lizardrs/LICENSE"
}}
"""
    (out_dir / "PKGBUILD").write_text(pkgbuild, encoding="utf-8")

    print(f"generated Homebrew, Scoop, and AUR manifests in {out_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
