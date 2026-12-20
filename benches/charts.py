#!/usr/bin/env python3
"""Render benchmark SVG charts from hyperfine-derived summary records."""

from __future__ import annotations

import argparse
import collections
import json
import math
import statistics
from pathlib import Path
from xml.sax.saxutils import escape

WIDTH = 1080
TEXT = "#111827"
MUTED = "#4b5563"
GRID = "#e5e7eb"
SURFACE = "#ffffff"
ACCENT = "#2563eb"
PROJECT_COLORS = (
    "#2563eb",
    "#dc2626",
    "#16a34a",
    "#d97706",
    "#7c3aed",
    "#0891b2",
    "#db2777",
    "#4d7c0f",
    "#475569",
    "#0f766e",
)


def _label(text: str) -> str:
    return escape(str(text), {'"': "&quot;"})


def _svg_text(
    x: float,
    y: float,
    text: str,
    *,
    size: int = 13,
    fill: str = TEXT,
    anchor: str = "start",
    weight: str = "400",
) -> str:
    return (
        f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size}" fill="{fill}" '
        f'text-anchor="{anchor}" font-weight="{weight}">{_label(text)}</text>'
    )


def _nice_step(max_value: float, divisions: int = 6) -> float:
    if max_value <= 0:
        return 1.0
    raw = max_value / divisions
    power = 10 ** math.floor(math.log10(raw))
    fraction = raw / power
    if fraction <= 1:
        multiple = 1
    elif fraction <= 2:
        multiple = 2
    elif fraction <= 5:
        multiple = 5
    else:
        multiple = 10
    return multiple * power


def _style() -> str:
    return (
        f"font-family: system-ui, -apple-system, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif; "
        f"background: {SURFACE}; color: {TEXT};"
    )


def _hyperfine_label(metadata: dict) -> str:
    version = metadata.get("hyperfine_version")
    return f"Hyperfine {version} summary means" if version else "Hyperfine summary means"


def language_speedups(records: list[dict]) -> dict[str, float]:
    grouped: dict[str, list[float]] = collections.defaultdict(list)
    for record in records:
        speedup = float(record.get("speedup_wall", 0.0))
        if speedup > 0:
            grouped[str(record["language"])].append(speedup)
    return {
        language: statistics.geometric_mean(values)
        for language, values in grouped.items()
        if values
    }


def render_language_chart(records: list[dict], metadata: dict) -> str:
    values = language_speedups(records)
    if not values:
        return _empty_svg("Geometric mean wall speedup by language")
    rows = sorted(values.items(), key=lambda item: (-item[1], item[0]))
    row_height = 23
    top = 96
    bottom = 58
    left = 136
    right = 90
    height = top + len(rows) * row_height + bottom
    plot_width = WIDTH - left - right
    maximum = max(value for _, value in rows)
    step = _nice_step(maximum)
    ceiling = math.ceil(maximum / step) * step

    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" '
        f'viewBox="0 0 {WIDTH} {height}" role="img" aria-labelledby="title desc">',
        '<title id="title">Geometric mean wall speedup by language</title>',
        '<desc id="desc">Hyperfine summary means for lizardrs compared with Python lizard '
        'across the real-world benchmark corpus.</desc>',
        f'<rect width="{WIDTH}" height="{height}" fill="{SURFACE}"/>',
        f'<g style="{_style()}">',
        _svg_text(28, 34, "Geometric mean wall speedup by language", size=22, weight="700"),
        _svg_text(
            28,
            58,
            f"{_hyperfine_label(metadata)} | {metadata.get('corpora', len(rows))} projects | "
            f"{len(rows)} languages | threads "
            + ", ".join(str(value) for value in metadata.get("threads", [])),
            size=13,
            fill=MUTED,
        ),
    ]

    for index in range(0, int(round(ceiling / step)) + 1):
        value = index * step
        x = left + (value / ceiling) * plot_width
        parts.append(
            f'<line x1="{x:.1f}" y1="{top - 8}" x2="{x:.1f}" y2="{top + len(rows) * row_height:.1f}" '
            f'stroke="{GRID}" stroke-width="1"/>'
        )
        parts.append(_svg_text(x, top + len(rows) * row_height + 20, f"{value:g}x", size=12, fill=MUTED, anchor="middle"))

    for index, (language, speedup) in enumerate(rows):
        y = top + index * row_height
        bar_width = max(2.0, (speedup / ceiling) * plot_width)
        parts.append(_svg_text(left - 10, y + 15, language, size=13, fill="#374151", anchor="end"))
        parts.append(
            f'<rect x="{left}" y="{y + 4}" width="{bar_width:.1f}" height="14" rx="2" fill="{ACCENT}"/>'
        )
        parts.append(_svg_text(left + bar_width + 7, y + 15, f"{speedup:.2f}x", size=12, fill=TEXT, weight="600"))

    parts.append(
        _svg_text(WIDTH / 2, height - 14, "Wall-clock speedup vs Python lizard (higher is better)", size=12, fill=MUTED, anchor="middle")
    )
    parts.extend(["</g>", "</svg>"])
    return "\n".join(parts) + "\n"


def _empty_svg(title: str) -> str:
    return "\n".join(
        [
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="180" '
            f'viewBox="0 0 {WIDTH} 180" role="img">',
            f'<rect width="{WIDTH}" height="180" fill="{SURFACE}"/>',
            f'<g style="{_style()}">',
            _svg_text(28, 42, title, size=22, weight="700"),
            _svg_text(28, 78, "No valid benchmark cases for this chart.", size=13, fill=MUTED),
            "</g>",
            "</svg>",
        ]
    ) + "\n"


def render_thread_chart(records: list[dict], metadata: dict) -> str:
    threads = sorted(int(value) for value in metadata.get("threads", []))
    by_project: dict[str, dict[int, float]] = collections.defaultdict(dict)
    for record in records:
        speedup = float(record.get("speedup_wall", 0.0))
        if speedup > 0:
            by_project[str(record["corpus"])][int(record["threads"])] = speedup
    if not by_project or len(threads) < 2:
        return _empty_svg("Thread scaling")

    projects = sorted(by_project)
    geomean_by_thread = {
        thread: statistics.geometric_mean(
            [values[thread] for values in by_project.values() if thread in values]
        )
        for thread in threads
        if any(thread in values for values in by_project.values())
    }
    maximum = max(
        [value for values in by_project.values() for value in values.values()]
        + list(geomean_by_thread.values())
    )
    step = _nice_step(maximum, divisions=5)
    ceiling = math.ceil(maximum / step) * step

    width = 1120
    height = 620
    left = 74
    right = 310
    top = 118
    bottom = 64
    plot_right = width - right
    plot_bottom = height - bottom
    plot_width = plot_right - left
    plot_height = plot_bottom - top

    def x_for(thread: int) -> float:
        if len(threads) == 1:
            return left + plot_width / 2
        index = threads.index(thread)
        return left + 42 + index * (plot_width - 84) / (len(threads) - 1)

    def y_for(value: float) -> float:
        return plot_bottom - (value / ceiling) * plot_height

    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="0 0 {width} {height}" role="img" aria-labelledby="title desc">',
        '<title id="title">Thread scaling across real-world projects</title>',
        '<desc id="desc">Wall-clock speedup versus Python lizard at several thread counts using '
        'hyperfine summary means.</desc>',
        f'<rect width="{width}" height="{height}" fill="{SURFACE}"/>',
        f'<g style="{_style()}">',
        _svg_text(28, 34, "Thread scaling on real-world projects", size=22, weight="700"),
        _svg_text(
            28,
            58,
            f"{_hyperfine_label(metadata)} | {len(projects)} projects | "
            f"{metadata.get('runs', 0)} runs + {metadata.get('warmup', 0)} warmup | "
            "wall-clock speedup vs Python lizard",
            size=13,
            fill=MUTED,
        ),
    ]

    for index in range(0, int(round(ceiling / step)) + 1):
        value = index * step
        y = y_for(value)
        parts.append(
            f'<line x1="{left}" y1="{y:.1f}" x2="{plot_right}" y2="{y:.1f}" stroke="{GRID}" stroke-width="1"/>'
        )
        parts.append(_svg_text(left - 10, y + 4, f"{value:g}x", size=12, fill=MUTED, anchor="end"))
    for thread in threads:
        x = x_for(thread)
        parts.append(
            f'<line x1="{x:.1f}" y1="{top}" x2="{x:.1f}" y2="{plot_bottom}" stroke="{GRID}" stroke-width="1"/>'
        )
        parts.append(_svg_text(x, plot_bottom + 24, f"t={thread}", size=12, fill=MUTED, anchor="middle"))

    for index, project in enumerate(projects):
        color = PROJECT_COLORS[index % len(PROJECT_COLORS)]
        points = [
            (thread, by_project[project][thread])
            for thread in threads
            if thread in by_project[project]
        ]
        if len(points) >= 2:
            coords = " ".join(f"{x_for(thread):.1f},{y_for(value):.1f}" for thread, value in points)
            parts.append(
                f'<polyline points="{coords}" fill="none" stroke="{color}" stroke-width="2" '
                'stroke-linejoin="round" stroke-linecap="round" opacity="0.9"/>'
            )
        for thread, value in points:
            x = x_for(thread)
            y = y_for(value)
            parts.append(
                f'<circle cx="{x:.1f}" cy="{y:.1f}" r="3.4" fill="{color}" stroke="{SURFACE}" stroke-width="1">'
                f"<title>{_label(project)} at t={thread}: {value:.2f}x</title></circle>"
            )

    geomean_points = [(thread, geomean_by_thread[thread]) for thread in threads if thread in geomean_by_thread]
    if len(geomean_points) >= 2:
        coords = " ".join(f"{x_for(thread):.1f},{y_for(value):.1f}" for thread, value in geomean_points)
        parts.append(
            f'<polyline points="{coords}" fill="none" stroke="{TEXT}" stroke-width="3.5" '
            'stroke-linejoin="round" stroke-linecap="round"/>'
        )
    for thread, value in geomean_points:
        x = x_for(thread)
        y = y_for(value)
        parts.append(
            f'<circle cx="{x:.1f}" cy="{y:.1f}" r="4.3" fill="{TEXT}" stroke="{SURFACE}" stroke-width="1.5">'
            f"<title>Geometric mean at t={thread}: {value:.2f}x</title></circle>"
        )

    legend_x = plot_right + 28
    legend_y = top + 2
    for index, project in enumerate(projects):
        color = PROJECT_COLORS[index % len(PROJECT_COLORS)]
        y = legend_y + index * 21
        parts.append(
            f'<line x1="{legend_x}" y1="{y}" x2="{legend_x + 18}" y2="{y}" stroke="{color}" stroke-width="2.5"/>'
        )
        parts.append(_svg_text(legend_x + 26, y + 4, project, size=12, fill=TEXT))
    y = legend_y + len(projects) * 21
    parts.append(
        f'<line x1="{legend_x}" y1="{y}" x2="{legend_x + 18}" y2="{y}" stroke="{TEXT}" stroke-width="3.5"/>'
    )
    parts.append(_svg_text(legend_x + 26, y + 4, f"Geomean ({len(projects)} projects)", size=12, fill=TEXT, weight="600"))

    parts.append(_svg_text(left + plot_width / 2, height - 16, "Worker threads (-t)", size=12, fill=MUTED, anchor="middle"))
    parts.extend(["</g>", "</svg>"])
    return "\n".join(parts) + "\n"


def write_charts(out: Path, records: list[dict], metadata: dict) -> list[Path]:
    out.mkdir(parents=True, exist_ok=True)
    written = []
    language_path = out / "speedup-by-language.svg"
    language_path.write_text(render_language_chart(records, metadata), encoding="utf-8")
    written.append(language_path)
    if len(metadata.get("threads", [])) > 2:
        thread_path = out / "thread-scaling.svg"
        thread_path.write_text(render_thread_chart(records, metadata), encoding="utf-8")
        written.append(thread_path)
    return written


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--results", type=Path, required=True, help="Directory containing summary.json")
    args = parser.parse_args()
    data = json.loads((args.results / "summary.json").read_text(encoding="utf-8"))
    paths = write_charts(args.results, data["records"], data["metadata"])
    for path in paths:
        print(path)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
