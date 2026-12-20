#!/usr/bin/env python3
"""Audit repository documentation links, formatting, and generated reports."""

from __future__ import annotations

import json
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FENCE = re.compile(r"^(\s*)(```|~~~)")
INLINE_CODE = re.compile(r"`[^`\n]*`")
LINK = re.compile(r"!?\[[^\]]*\]\(([^)\s]+)(?:\s+[\"'][^\"']*[\"'])?\)")
HEADING = re.compile(r"^(#{1,6})\s+(.+?)\s*$", re.MULTILINE)
BANNED_PROSE = (("—", "em dash"), ("–", "en dash"), (" -- ", "spaced double dash"))


def document_files() -> list[Path]:
    files = set(ROOT.glob("*.md"))
    files.update((ROOT / "docs").glob("*.md"))
    files.add(ROOT / "benches" / "RESEARCH.md")
    files.update((ROOT / "benches" / "results").glob("*/*.md"))
    pr_template = ROOT / ".github" / "pull_request_template.md"
    if pr_template.is_file():
        files.add(pr_template)
    return sorted(path for path in files if path.is_file())


def without_code(text: str) -> str:
    lines: list[str] = []
    in_fence = False
    for line in text.splitlines():
        if FENCE.match(line):
            in_fence = not in_fence
            lines.append("")
            continue
        lines.append("" if in_fence else line)
    return INLINE_CODE.sub("", "\n".join(lines))


def slugify(heading: str) -> str:
    text = re.sub(r"`([^`]*)`", r"\1", heading)
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = text.strip().lower()
    text = re.sub(r"[^\w\s-]", "", text)
    return re.sub(r"\s+", "-", text)


def anchors(path: Path) -> set[str]:
    text = path.read_text(encoding="utf-8")
    return {slugify(match.group(2)) for match in HEADING.finditer(text)}


def check_markdown(path: Path, errors: list[str]) -> None:
    text = path.read_text(encoding="utf-8")
    relative = path.relative_to(ROOT)
    if not text.endswith("\n"):
        errors.append(f"{relative}: missing final newline")
    for number, line in enumerate(text.splitlines(), 1):
        if line.rstrip(" \t") != line:
            errors.append(f"{relative}:{number}: trailing whitespace")
        if "\t" in line:
            errors.append(f"{relative}:{number}: tab character")
    if sum(1 for line in text.splitlines() if FENCE.match(line)) % 2:
        errors.append(f"{relative}: unbalanced code fence")

    prose = without_code(text)
    for line_number, line in enumerate(prose.splitlines(), 1):
        for marker, label in BANNED_PROSE:
            if marker in line:
                errors.append(f"{relative}:{line_number}: {label} in prose")

    for match in LINK.finditer(prose):
        target = match.group(1).strip()
        if target.startswith(("http://", "https://", "mailto:")):
            continue
        if target.startswith("#"):
            if target[1:] not in anchors(path):
                errors.append(f"{relative}: missing anchor {target}")
            continue
        file_part, _, anchor = target.partition("#")
        resolved = (path.parent / file_part).resolve()
        if not resolved.is_relative_to(ROOT.resolve()) or not resolved.exists():
            errors.append(f"{relative}: missing link target {target}")
        elif anchor and resolved.suffix == ".md" and anchor not in anchors(resolved):
            errors.append(f"{relative}: missing anchor {target}")


def check_generated_reports(errors: list[str]) -> None:
    required_record_fields = {
        "rust_wall_ms",
        "rust_wall_stddev_ms",
        "rust_wall_median_ms",
        "rust_wall_min_ms",
        "rust_wall_max_ms",
        "python_wall_ms",
        "python_wall_stddev_ms",
        "python_cpu_stddev_ms",
        "python_rss_stddev_mib",
    }
    for suite in ("realworld", "realworld-threads"):
        directory = ROOT / "benches" / "results" / suite
        summary_path = directory / "summary.json"
        if not summary_path.is_file():
            errors.append(f"{summary_path.relative_to(ROOT)}: missing generated report")
            continue
        data = json.loads(summary_path.read_text(encoding="utf-8"))
        if not data.get("metadata", {}).get("hyperfine_version"):
            errors.append(f"{summary_path.relative_to(ROOT)}: missing hyperfine metadata")
        for record in data.get("records", []):
            missing = required_record_fields - set(record)
            if missing:
                errors.append(
                    f"{summary_path.relative_to(ROOT)}: record missing {', '.join(sorted(missing))}"
                )
                break
        markdown = (directory / "summary.md").read_text(encoding="utf-8")
        if "| Hyperfine |" not in markdown:
            errors.append(f"{directory.relative_to(ROOT)}/summary.md: missing Hyperfine setting")
        for svg in sorted(directory.glob("*.svg")):
            try:
                ET.parse(svg)
            except ET.ParseError as error:
                errors.append(f"{svg.relative_to(ROOT)}: invalid SVG ({error})")


def main() -> int:
    errors: list[str] = []
    files = document_files()
    for path in files:
        check_markdown(path, errors)
    check_generated_reports(errors)
    if errors:
        for error in errors:
            print(f"error: {error}", file=sys.stderr)
        return 1
    print(f"docs ok: {len(files)} Markdown files and generated benchmark reports")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
