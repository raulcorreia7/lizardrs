#!/usr/bin/env python3
"""Fetch or validate the pinned real-world benchmark corpora.

Examples:
  python3 benches/corpora.py check
  python3 benches/corpora.py fetch
  python3 benches/corpora.py fetch c rust python
  python3 benches/corpora.py fetch --list
  python3 benches/corpora.py check --fetched
"""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
import tomllib
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_MANIFEST = ROOT / "benches" / "corpora.toml"
DEFAULT_LOCK = ROOT / "benches" / "corpora.lock"
DEFAULT_DIR = ROOT / "benches" / "corpora"


def load_manifest(path: Path) -> list[dict[str, str]]:
    with path.open("rb") as handle:
        data = tomllib.load(handle)
    repos = []
    for raw in data.get("repo", []):
        repos.append(
            {
                "lang": raw.get("lang", ""),
                "name": raw.get("name", ""),
                "url": raw.get("url", ""),
                "subdir": raw.get("subdir", "."),
                "description": raw.get("description", ""),
            }
        )
    return repos


def load_pins(path: Path) -> dict[tuple[str, str], str]:
    pins: dict[tuple[str, str], str] = {}
    if not path.is_file():
        return pins
    with path.open(encoding="utf-8") as handle:
        for line in handle:
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            key, rev = line.split("\t", 1)
            lang, name = key.split("/", 1)
            pins[(lang, name)] = rev
    return pins


def selected(repos: list[dict[str, str]], filters: list[str]) -> list[dict[str, str]]:
    wanted = set(filters)
    if not wanted or "all" in wanted:
        return repos
    return [repo for repo in repos if repo["lang"] in wanted]


def run_git(args: list[str], *, capture: bool = False) -> str:
    result = subprocess.run(
        ["git", *args],
        check=False,
        text=True,
        capture_output=capture,
    )
    if result.returncode != 0:
        message = result.stderr.strip() if capture else ""
        raise RuntimeError(message or f"git {' '.join(args)} failed")
    return result.stdout.strip() if capture else ""


def fetch_one(repo: dict[str, str], rev: str, root: Path, force: bool) -> str:
    dest = root / repo["lang"] / repo["name"]
    if (dest / ".git").is_dir():
        current = run_git(["-C", str(dest), "rev-parse", "HEAD"], capture=True)
        if rev and current != rev:
            run_git(["-C", str(dest), "fetch", "--depth", "1", "--no-tags", "origin", rev])
            run_git(["-C", str(dest), "checkout", "--detach", "--force", rev])
            status = f"[pin]    {repo['lang']}/{repo['name']} {current[:12]} -> {rev[:12]}"
        elif not rev and force:
            run_git(["-C", str(dest), "pull", "--ff-only", "--depth", "1"])
            status = f"[update] {repo['lang']}/{repo['name']}"
        else:
            status = f"[skip]   {repo['lang']}/{repo['name']} @ {(rev or current)[:12]}"
    else:
        if dest.exists():
            shutil.rmtree(dest)
        dest.parent.mkdir(parents=True, exist_ok=True)
        if rev:
            dest.mkdir(parents=True)
            run_git(["-C", str(dest), "init", "-q"])
            run_git(["-C", str(dest), "remote", "add", "origin", repo["url"]])
            run_git(["-C", str(dest), "fetch", "--depth", "1", "--no-tags", "origin", rev])
            run_git(["-C", str(dest), "checkout", "--detach", "FETCH_HEAD"])
            status = f"[clone]  {repo['lang']}/{repo['name']} @ {rev[:12]}"
        else:
            run_git(["clone", "--depth", "1", "--single-branch", repo["url"], str(dest)])
            status = f"[clone]  {repo['lang']}/{repo['name']} <- {repo['url']}"
    target = dest if repo["subdir"] == "." else dest / repo["subdir"]
    if not target.is_dir():
        raise RuntimeError(f"configured subdir missing after fetch: {target}")
    return status


def cmd_fetch(args: argparse.Namespace) -> int:
    manifest = Path(args.manifest)
    lock = Path(args.lock)
    root = Path(args.dir)
    repos = selected(load_manifest(manifest), args.langs)
    pins = load_pins(lock)
    if not repos:
        print(f"error: no repositories matched: {' '.join(args.langs)}", file=sys.stderr)
        return 1

    if args.list:
        print(f"{'language':<12} {'project':<26} {'revision':<40} {'subdir'}")
        for repo in repos:
            rev = pins.get((repo["lang"], repo["name"]), "")
            print(f"{repo['lang']:<12} {repo['name']:<26} {rev or 'unpinned':<40} {repo['subdir']}")
        return 0

    if shutil.which("git") is None:
        print("error: git is required", file=sys.stderr)
        return 1
    missing = [repo for repo in repos if not pins.get((repo["lang"], repo["name"]))]
    if missing:
        print("error: missing pins in lockfile:", file=sys.stderr)
        for repo in missing:
            print(f"  {repo['lang']}/{repo['name']}", file=sys.stderr)
        return 1

    processed = 0
    for repo in repos:
        rev = pins[(repo["lang"], repo["name"])]
        try:
            print(fetch_one(repo, rev, root, args.force))
        except RuntimeError as error:
            print(f"error: {repo['lang']}/{repo['name']}: {error}", file=sys.stderr)
            return 1
        processed += 1
    print(f"done: processed {processed} repository entry(s) under {root}")
    return 0


def cmd_check(args: argparse.Namespace) -> int:
    manifest = Path(args.manifest)
    lock = Path(args.lock)
    root = Path(args.dir)
    repos = load_manifest(manifest)
    pins = load_pins(lock)
    counts: dict[str, list[str]] = defaultdict(list)
    errors: list[str] = []
    seen: set[tuple[str, str]] = set()

    for repo in repos:
        lang, name = repo["lang"], repo["name"]
        key = (lang, name)
        if not lang or not name or not repo["url"].startswith("https://"):
            errors.append(f"invalid repo entry: {repo}")
            continue
        if key in seen:
            errors.append(f"duplicate repo: {lang}/{name}")
        seen.add(key)
        counts[lang].append(name)
        rev = pins.get(key)
        if rev is None:
            errors.append(f"missing pin: {lang}/{name}")
        elif len(rev) != 40 or any(ch not in "0123456789abcdef" for ch in rev.lower()):
            errors.append(f"invalid commit SHA for {lang}/{name}: {rev!r}")
        if not repo["subdir"]:
            errors.append(f"empty subdir: {lang}/{name}")

        if args.fetched:
            checkout = root / lang / name
            if not (checkout / ".git").is_dir():
                errors.append(f"not fetched: {checkout}")
                continue
            actual = run_git(["-C", str(checkout), "rev-parse", "HEAD"], capture=True)
            if rev and actual != rev:
                errors.append(f"pin mismatch for {lang}/{name}: {actual} != {rev}")
            target = checkout if repo["subdir"] == "." else checkout / repo["subdir"]
            if not target.is_dir():
                errors.append(f"missing subdir: {target}")

    for lang in sorted(counts):
        projects = ", ".join(counts[lang])
        print(f"{lang:<12} {len(counts[lang]):>2} project(s): {projects}")
        if len(counts[lang]) < 3:
            errors.append(f"{lang}: {len(counts[lang])} project(s), expected at least 3")

    if errors:
        print("\nCorpus validation failed:", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    print(
        f"\nValidated {len(seen)} projects across {len(counts)} language categories "
        f"(at least 3 per category, all revisions pinned)."
    )
    if args.fetched:
        print(f"Fetched checkouts verified under {root}.")
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", default=str(DEFAULT_MANIFEST))
    parser.add_argument("--lock", default=str(DEFAULT_LOCK))
    parser.add_argument("--dir", default=str(DEFAULT_DIR))
    sub = parser.add_subparsers(dest="command", required=True)

    fetch = sub.add_parser("fetch", help="fetch or update pinned corpora")
    fetch.add_argument("langs", nargs="*", help="language groups (default: all)")
    fetch.add_argument("--list", action="store_true")
    fetch.add_argument("--force", action="store_true", help="pull unpinned repos")
    fetch.set_defaults(func=cmd_fetch)

    check = sub.add_parser("check", help="validate manifest, pins, and optional checkouts")
    check.add_argument("--fetched", action="store_true")
    check.set_defaults(func=cmd_check)
    return parser


def main() -> int:
    args = build_parser().parse_args()
    try:
        return args.func(args)
    except RuntimeError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
