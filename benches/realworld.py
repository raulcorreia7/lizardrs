#!/usr/bin/env python3
"""Benchmark lizardrs against the original Python lizard on real-world corpora."""

from __future__ import annotations

import argparse
import collections
import csv
import io
import json
import os
import shlex
import shutil
import statistics
import subprocess
import sys
import tomllib
from pathlib import Path

try:
    from .charts import write_charts
except ImportError:
    from charts import write_charts

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_MANIFEST = ROOT / "benches" / "corpora.toml"
DEFAULT_LOCK = ROOT / "benches" / "corpora.lock"
DEFAULT_CORPORA = ROOT / "benches" / "corpora"
DEFAULT_OUT = ROOT / "benches" / "results" / "realworld"
METRICS = "time_wall_clock:ms,time_cpu:ms,time_user:ms,time_system:ms,memory_peak_resident:MiB"
ALIASES = {"c": "cpp", "objc": "objectivec"}
SUMMARY_STATS = ("mean", "stddev", "median", "min", "max")
SECONDS_PER_UNIT = {
    "nanosecond": 1e-9,
    "microsecond": 1e-6,
    "millisecond": 1e-3,
    "second": 1.0,
    "minute": 60.0,
}
BYTES_PER_UNIT = {
    "byte": 1.0,
    "kilobyte": 1e3,
    "kibibyte": 1024.0,
    "megabyte": 1e6,
    "mebibyte": 1024.0**2,
    "gigabyte": 1e9,
    "gibibyte": 1024.0**3,
    "terabyte": 1e12,
    "tebibyte": 1024.0**4,
}
RECORD_FIELDS = [
    "language",
    "corpus",
    "threads",
    "rust_wall_ms",
    "rust_wall_stddev_ms",
    "rust_wall_median_ms",
    "rust_wall_min_ms",
    "rust_wall_max_ms",
    "rust_cpu_ms",
    "rust_cpu_stddev_ms",
    "rust_user_ms",
    "rust_user_stddev_ms",
    "rust_system_ms",
    "rust_system_stddev_ms",
    "rust_rss_mib",
    "rust_rss_stddev_mib",
    "python_wall_ms",
    "python_wall_stddev_ms",
    "python_wall_median_ms",
    "python_wall_min_ms",
    "python_wall_max_ms",
    "python_cpu_ms",
    "python_cpu_stddev_ms",
    "python_user_ms",
    "python_user_stddev_ms",
    "python_system_ms",
    "python_system_stddev_ms",
    "python_rss_mib",
    "python_rss_stddev_mib",
    "rust_failed",
    "python_failed",
    "speedup_wall",
]


def parse_threads(value: str) -> list[int]:
    values = []
    for part in value.replace(",", " ").split():
        threads = int(part)
        if threads < 1:
            raise ValueError("thread counts must be positive")
        values.append(threads)
    if not values:
        raise ValueError("no thread counts selected")
    return values


def load_manifest(path: Path) -> list[dict[str, str]]:
    with path.open("rb") as handle:
        data = tomllib.load(handle)
    return [
        {
            "lang": raw.get("lang", ""),
            "name": raw.get("name", ""),
            "url": raw.get("url", ""),
            "subdir": raw.get("subdir", "."),
        }
        for raw in data.get("repo", [])
    ]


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


def detect_python(explicit: str | None) -> str:
    if explicit:
        return explicit
    env_python = os.environ.get("PYTHON")
    if env_python:
        return env_python
    for candidate in (ROOT / ".venv/bin/python", ROOT.parent / "lizardrs/.venv/bin/python"):
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return str(candidate)
    return "python3"


def reference_pythonpath() -> str | None:
    if os.environ.get("PYTHONPATH"):
        return os.environ["PYTHONPATH"]
    local = ROOT.parent / "lizard"
    if local.is_dir():
        return str(local)
    return None


def make_env() -> dict[str, str]:
    env = os.environ.copy()
    pythonpath = reference_pythonpath()
    if pythonpath is not None:
        env["PYTHONPATH"] = pythonpath
    return env


def command_string(parts: list[str], timeout_bin: str | None, timeout: int) -> str:
    if timeout_bin:
        parts = [timeout_bin, "--signal=TERM", "--kill-after=5", f"{timeout}s", *parts]
    return shlex.join(parts)


def hyperfine_command(
    hyperfine: str,
    rust_bin: str,
    python_bin: str,
    target: Path,
    alias: str,
    threads: int,
    timer: tuple[str | None, int],
    runs: int,
    warmup: int,
    output_json: Path,
) -> list[str]:
    timeout_bin, timeout = timer
    rust_cmd = command_string(
        [rust_bin, "-t", str(threads), "-l", alias, "--csv", str(target)],
        timeout_bin,
        timeout,
    )
    python_cmd = command_string(
        [python_bin, "-m", "lizard", "-t", str(threads), "-l", alias, "--csv", str(target)],
        timeout_bin,
        timeout,
    )
    return [
        hyperfine,
        "--shell=bash",
        "--ignore-failure=124,137",
        "--warmup",
        str(warmup),
        "--runs",
        str(runs),
        "--metrics",
        METRICS,
        "--export-json",
        str(output_json),
        "--command-name",
        "lizardrs",
        "--command-name",
        "python-lizard",
        rust_cmd,
        python_cmd,
    ]


def metric_scale(metric: str, unit: str | None) -> float:
    table = BYTES_PER_UNIT if metric == "memory_peak_resident" else SECONDS_PER_UNIT
    if unit not in table:
        raise ValueError(f"unsupported hyperfine unit {unit!r} for {metric}")
    return table[unit]


def summarize_result(result: dict) -> dict[str, float | int | None]:
    measurements = result.get("measurements", [])
    failed = sum(1 for item in measurements if item.get("exit_code", 0) != 0)
    summary = result.get("summary")
    if not isinstance(summary, dict):
        raise ValueError("hyperfine JSON result is missing its summary object")

    def stats(metric: str, scale: float) -> dict[str, float | None]:
        entry = summary.get(metric)
        if not isinstance(entry, dict):
            raise ValueError(f"hyperfine summary is missing metric {metric}")
        factor = metric_scale(metric, entry.get("unit")) * scale
        if failed:
            return {name: 0.0 for name in SUMMARY_STATS}
        return {
            name: None if entry.get(name) is None else float(entry[name]) * factor
            for name in SUMMARY_STATS
        }

    wall = stats("time_wall_clock", 1000.0)
    cpu = stats("time_cpu", 1000.0)
    user = stats("time_user", 1000.0)
    system = stats("time_system", 1000.0)
    rss = stats("memory_peak_resident", 1.0 / (1024.0 * 1024.0))
    return {
        "wall_ms": wall["mean"],
        "wall_stddev_ms": wall["stddev"],
        "wall_median_ms": wall["median"],
        "wall_min_ms": wall["min"],
        "wall_max_ms": wall["max"],
        "cpu_ms": cpu["mean"],
        "cpu_stddev_ms": cpu["stddev"],
        "user_ms": user["mean"],
        "user_stddev_ms": user["stddev"],
        "system_ms": system["mean"],
        "system_stddev_ms": system["stddev"],
        "rss_mib": rss["mean"],
        "rss_stddev_mib": rss["stddev"],
        "failed": failed,
    }


def parse_hyperfine_output(path: Path) -> tuple[dict[str, dict], str | None]:
    with path.open(encoding="utf-8") as handle:
        data = json.load(handle)
    metadata = data.get("metadata", {})
    results = {result.get("name"): result for result in data.get("results", [])}
    return results, metadata.get("hyperfine_version")


def make_record(language: str, name: str, threads: int, rust: dict, python: dict) -> dict:
    speedup = (
        python["wall_ms"] / rust["wall_ms"]
        if rust["wall_ms"] and python["wall_ms"] and not rust["failed"] and not python["failed"]
        else 0.0
    )
    return {
        "language": language,
        "corpus": f"{language}/{name}",
        "threads": threads,
        "rust_wall_ms": rust["wall_ms"],
        "rust_wall_stddev_ms": rust["wall_stddev_ms"],
        "rust_wall_median_ms": rust["wall_median_ms"],
        "rust_wall_min_ms": rust["wall_min_ms"],
        "rust_wall_max_ms": rust["wall_max_ms"],
        "rust_cpu_ms": rust["cpu_ms"],
        "rust_cpu_stddev_ms": rust["cpu_stddev_ms"],
        "rust_user_ms": rust["user_ms"],
        "rust_user_stddev_ms": rust["user_stddev_ms"],
        "rust_system_ms": rust["system_ms"],
        "rust_system_stddev_ms": rust["system_stddev_ms"],
        "rust_rss_mib": rust["rss_mib"],
        "rust_rss_stddev_mib": rust["rss_stddev_mib"],
        "python_wall_ms": python["wall_ms"],
        "python_wall_stddev_ms": python["wall_stddev_ms"],
        "python_wall_median_ms": python["wall_median_ms"],
        "python_wall_min_ms": python["wall_min_ms"],
        "python_wall_max_ms": python["wall_max_ms"],
        "python_cpu_ms": python["cpu_ms"],
        "python_cpu_stddev_ms": python["cpu_stddev_ms"],
        "python_user_ms": python["user_ms"],
        "python_user_stddev_ms": python["user_stddev_ms"],
        "python_system_ms": python["system_ms"],
        "python_system_stddev_ms": python["system_stddev_ms"],
        "python_rss_mib": python["rss_mib"],
        "python_rss_stddev_mib": python["rss_stddev_mib"],
        "rust_failed": rust["failed"],
        "python_failed": python["failed"],
        "speedup_wall": speedup,
    }


def canonical_rows(csv_text: str) -> collections.Counter:
    rows = collections.Counter()
    for row in csv.reader(io.StringIO(csv_text)):
        if len(row) < 11:
            continue
        normalized = list(row)
        normalized[6] = "<file>"
        name = normalized[5].split("@", 1)[0]
        normalized[5] = name
        rows[tuple(normalized)] += 1
    return rows


def check_parity(
    rust_bin: str,
    python_bin: str,
    target: Path,
    alias: str,
    env: dict[str, str],
    timeout_bin: str | None,
    timeout: int,
) -> tuple[bool, str]:
    commands = [
        [rust_bin, "-t", "1", "-l", alias, "--csv", str(target)],
        [python_bin, "-m", "lizard", "-t", "1", "-l", alias, "--csv", str(target)],
    ]
    outputs = []
    for command in commands:
        if timeout_bin:
            command = [timeout_bin, "--signal=TERM", "--kill-after=5", f"{timeout}s", *command]
        result = subprocess.run(command, capture_output=True, text=True, env=env)
        if result.returncode != 0:
            return False, result.stderr.strip() or f"exit {result.returncode}"
        outputs.append(result.stdout)
    rust_rows = canonical_rows(outputs[0])
    python_rows = canonical_rows(outputs[1])
    only_rust = rust_rows - python_rows
    only_python = python_rows - rust_rows
    if only_rust or only_python:
        return False, f"rust_only={sum(only_rust.values())} python_only={sum(only_python.values())}"
    return True, "identical canonical rows"


def format_mean_sd(mean: float, stddev: float | None, digits: int = 3) -> str:
    if stddev is None:
        return f"{mean:.{digits}f}"
    return f"{mean:.{digits}f} ± {stddev:.{digits}f}"


def table(headers: list[str], rows: list[list[str]]) -> str:
    widths = [len(header) for header in headers]
    for row in rows:
        for idx, cell in enumerate(row):
            widths[idx] = max(widths[idx], len(cell))
    line = "  ".join(header.ljust(widths[idx]) for idx, header in enumerate(headers))
    sep = "  ".join("-" * width for width in widths)
    body = [
        "  ".join(cell.ljust(widths[idx]) for idx, cell in enumerate(row))
        for row in rows
    ]
    return "\n".join([line, sep, *body])


def write_projects(out: Path, records: list[dict], metadata: dict) -> None:
    grouped: dict[tuple[str, str], list[dict]] = collections.defaultdict(list)
    for record in records:
        grouped[(record["language"], record["corpus"])].append(record)

    rows: list[dict[str, str | int]] = []
    for (language, corpus), project_records in sorted(grouped.items()):
        project_records = sorted(project_records, key=lambda row: row["threads"])
        valid_rows = [row for row in project_records if row["speedup_wall"] > 0]
        speedups = [row["speedup_wall"] for row in valid_rows]
        rust_wall = statistics.mean(row["rust_wall_ms"] for row in valid_rows) if valid_rows else 0.0
        python_wall = statistics.mean(row["python_wall_ms"] for row in valid_rows) if valid_rows else 0.0
        rust_cpu = statistics.mean(row["rust_cpu_ms"] for row in valid_rows) if valid_rows else 0.0
        python_cpu = statistics.mean(row["python_cpu_ms"] for row in valid_rows) if valid_rows else 0.0
        rust_rss = statistics.mean(row["rust_rss_mib"] for row in valid_rows) if valid_rows else 0.0
        python_rss = statistics.mean(row["python_rss_mib"] for row in valid_rows) if valid_rows else 0.0
        geomean = statistics.geometric_mean(speedups) if speedups else 0.0
        cpu_ratio = python_cpu / rust_cpu if rust_cpu else 0.0
        rss_ratio = rust_rss / python_rss if python_rss else 0.0
        by_thread = "; ".join(
            f"t={row['threads']} {row['speedup_wall']:.2f}x"
            if row["speedup_wall"] > 0
            else f"t={row['threads']} n/a"
            for row in project_records
        )
        rows.append(
            {
                "language": language,
                "project": corpus,
                "threads": ",".join(str(row["threads"]) for row in project_records),
                "valid_cases": f"{len(valid_rows)}/{len(project_records)}",
                "lizardrs_wall_ms": f"{rust_wall:.3f}",
                "python_wall_ms": f"{python_wall:.3f}",
                "geomean_speedup": f"{geomean:.2f}x" if geomean > 0 else "n/a",
                "speedup_by_thread": by_thread,
                "cpu_ratio": f"{cpu_ratio:.2f}x" if cpu_ratio > 0 else "n/a",
                "rss_ratio": f"{rss_ratio:.2f}x" if rss_ratio > 0 else "n/a",
                "rust_failed": sum(row["rust_failed"] for row in project_records),
                "python_failed": sum(row["python_failed"] for row in project_records),
            }
        )

    fields = [
        "language",
        "project",
        "threads",
        "valid_cases",
        "lizardrs_wall_ms",
        "python_wall_ms",
        "geomean_speedup",
        "speedup_by_thread",
        "cpu_ratio",
        "rss_ratio",
        "rust_failed",
        "python_failed",
    ]
    with (out / "projects.csv").open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=fields, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)

    valid_cases = sum(1 for record in records if record["speedup_wall"] > 0)
    overall_speedups = [record["speedup_wall"] for record in records if record["speedup_wall"] > 0]
    overall_geomean = statistics.geometric_mean(overall_speedups) if overall_speedups else 0.0
    failed_rust = sum(record["rust_failed"] for record in records)
    failed_python = sum(record["python_failed"] for record in records)
    markdown = [
        "# Per-project benchmark results",
        "",
        "| Setting | Value |",
        "| --- | --- |",
        f"| Hyperfine | {metadata.get('hyperfine_version', 'unknown')} |",
        f"| Corpora | {metadata.get('corpora', len(grouped))} projects / {len({row['language'] for row in rows})} languages |",
        f"| Threads | {', '.join(str(value) for value in metadata.get('threads', []))} |",
        f"| Runs / warmup | {metadata.get('runs', 0)} / {metadata.get('warmup', 0)} |",
        f"| Command timeout | {metadata.get('timeout', 0)} s |",
        f"| Valid cases | {valid_cases} / {len(records)} |",
        f"| Failed command samples (rust/python) | {failed_rust} / {failed_python} |",
        f"| Geometric mean wall speedup | {overall_geomean:.2f}x |",
        "",
        "One row per project. Values aggregate hyperfine summary means over valid thread "
        "cases; CPU ratio is mean Python CPU divided by mean lizardrs CPU, and RSS ratio "
        "is mean lizardrs RSS divided by mean Python RSS. Per-case hyperfine mean, "
        "standard deviation, median, minimum, and maximum remain in "
        "[summary.md](summary.md), [summary.csv](summary.csv), and [summary.json](summary.json).",
        "",
        "![Geometric mean wall speedup by language](speedup-by-language.svg)",
        "",
        "| Language | Project | Threads | Valid | lizardrs wall mean (ms) | Python wall mean (ms) | Geomean speedup | Speedup by thread | CPU ratio | RSS ratio | Failed (R/P) |",
        "| --- | --- | --- | ---: | ---: | ---: | ---: | --- | ---: | ---: | ---: |",
    ]
    for row in rows:
        markdown.append(
            f"| {row['language']} | {row['project']} | {row['threads']} | {row['valid_cases']} | "
            f"{row['lizardrs_wall_ms']} | {row['python_wall_ms']} | {row['geomean_speedup']} | "
            f"{row['speedup_by_thread']} | {row['cpu_ratio']} | {row['rss_ratio']} | "
            f"{row['rust_failed']}/{row['python_failed']} |"
        )
    (out / "projects.md").write_text("\n".join(markdown) + "\n", encoding="utf-8")


def write_reports(out: Path, records: list[dict], metadata: dict) -> None:
    fields = RECORD_FIELDS
    with (out / "summary.json").open("w", encoding="utf-8") as handle:
        json.dump({"metadata": metadata, "records": records}, handle, indent=2, sort_keys=True)
        handle.write("\n")
    with (out / "summary.csv").open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=fields, lineterminator="\n")
        writer.writeheader()
        writer.writerows({field: record[field] for field in fields} for record in records)

    by_lang: dict[str, list[dict]] = collections.defaultdict(list)
    by_lang_thread: dict[str, dict[int, list[float]]] = collections.defaultdict(lambda: collections.defaultdict(list))
    for record in records:
        by_lang[record["language"]].append(record)
        if record["speedup_wall"] > 0:
            by_lang_thread[record["language"]][record["threads"]].append(record["speedup_wall"])

    overall_speedups = [record["speedup_wall"] for record in records if record["speedup_wall"] > 0]
    overall_geomean = statistics.geometric_mean(overall_speedups) if overall_speedups else 0.0
    valid_cases = len(overall_speedups)
    failed_python = sum(record["python_failed"] for record in records)
    failed_rust = sum(record["rust_failed"] for record in records)

    markdown = [
        "# Real-world benchmark summary",
        "",
        "| Setting | Value |",
        "| --- | --- |",
        f"| Hyperfine | {metadata.get('hyperfine_version', 'unknown')} |",
        f"| Corpora | {metadata['corpora']} projects / {len(by_lang)} languages |",
        f"| Threads | {', '.join(str(value) for value in metadata['threads'])} |",
        f"| Runs / warmup | {metadata['runs']} / {metadata['warmup']} |",
        f"| Command timeout | {metadata['timeout']} s |",
        f"| Valid cases | {valid_cases} / {len(records)} |",
        f"| Failed command samples (rust/python) | {failed_rust} / {failed_python} |",
        f"| Geometric mean wall speedup | {overall_geomean:.2f}x |",
        "",
        "Per-project results: [projects.md](projects.md) ([projects.csv](projects.csv))",
        "",
        "Timing, CPU, and memory figures come from hyperfine summary statistics. Case rows "
        "show hyperfine mean ± standard deviation; single-run cases have no standard deviation. "
        "Failed commands are excluded from timing figures and speedup.",
        "",
        "![Geometric mean wall speedup by language](speedup-by-language.svg)",
        "",
        "## By language",
        "",
        "| Language | Projects | Cases | Geomean speedup | Min | Max | lizardrs wall mean (ms) | Python wall mean (ms) | CPU ratio | RSS ratio |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for lang in sorted(by_lang):
        rows = by_lang[lang]
        speedups = [row["speedup_wall"] for row in rows if row["speedup_wall"] > 0]
        valid_rows = [row for row in rows if row["speedup_wall"] > 0]
        geomean = statistics.geometric_mean(speedups) if speedups else 0.0
        lo = min(speedups) if speedups else 0.0
        hi = max(speedups) if speedups else 0.0
        if valid_rows:
            rust_wall = statistics.mean(row["rust_wall_ms"] for row in valid_rows)
            python_wall = statistics.mean(row["python_wall_ms"] for row in valid_rows)
            rust_cpu = statistics.mean(row["rust_cpu_ms"] for row in valid_rows)
            python_cpu = statistics.mean(row["python_cpu_ms"] for row in valid_rows)
            rust_rss = statistics.mean(row["rust_rss_mib"] for row in valid_rows)
            python_rss = statistics.mean(row["python_rss_mib"] for row in valid_rows)
            cpu_ratio = python_cpu / rust_cpu if rust_cpu else 0.0
            rss_ratio = rust_rss / python_rss if python_rss else 0.0
        else:
            rust_wall = python_wall = rust_cpu = python_cpu = rust_rss = python_rss = cpu_ratio = rss_ratio = 0.0
        projects = len({row["corpus"] for row in rows})
        markdown.append(
            f"| {lang} | {projects} | {len(rows)} | {geomean:.2f}x | {lo:.2f}x | {hi:.2f}x | "
            f"{rust_wall:.2f} | {python_wall:.2f} | {cpu_ratio:.2f}x | {rss_ratio:.2f}x |"
        )

    markdown.extend(
        [
            "",
            "## Thread scaling (geometric mean wall speedup)",
            "",
            "| Language | " + " | ".join(f"t={value}" for value in metadata["threads"]) + " |",
            "| --- | " + " | ".join("---:" for _ in metadata["threads"]) + " |",
        ]
    )
    for lang in sorted(by_lang):
        cells = []
        for value in metadata["threads"]:
            speedups = by_lang_thread[lang].get(value, [])
            cells.append(f"{statistics.geometric_mean(speedups):.2f}x" if speedups else "-")
        markdown.append(f"| {lang} | " + " | ".join(cells) + " |")
    markdown.extend(
        [
            "",
            "## Case results",
            "",
            "| Language | Corpus | Threads | lizardrs wall (ms, mean ± sd) | Python wall (ms, mean ± sd) | Speedup | lizardrs CPU (ms, mean ± sd) | Python CPU (ms, mean ± sd) | lizardrs RSS (MiB, mean ± sd) | Python RSS (MiB, mean ± sd) | Failed (R/P) |",
            "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
        ]
    )

    def metric_cell(record: dict, failed: str, value: str, stddev: str, digits: int) -> str:
        if record[failed]:
            return "n/a"
        return format_mean_sd(record[value], record[stddev], digits)

    for record in records:
        speedup = f"{record['speedup_wall']:.2f}x" if record["speedup_wall"] > 0 else "n/a"
        markdown.append(
            f"| {record['language']} | {record['corpus']} | {record['threads']} | "
            f"{metric_cell(record, 'rust_failed', 'rust_wall_ms', 'rust_wall_stddev_ms', 3)} | "
            f"{metric_cell(record, 'python_failed', 'python_wall_ms', 'python_wall_stddev_ms', 3)} | {speedup} | "
            f"{metric_cell(record, 'rust_failed', 'rust_cpu_ms', 'rust_cpu_stddev_ms', 3)} | "
            f"{metric_cell(record, 'python_failed', 'python_cpu_ms', 'python_cpu_stddev_ms', 3)} | "
            f"{metric_cell(record, 'rust_failed', 'rust_rss_mib', 'rust_rss_stddev_mib', 2)} | "
            f"{metric_cell(record, 'python_failed', 'python_rss_mib', 'python_rss_stddev_mib', 2)} | "
            f"{record['rust_failed']}/{record['python_failed']} |"
        )
    if len(metadata["threads"]) > 2:
        markdown.extend(["", "![Thread scaling](thread-scaling.svg)"])
    (out / "summary.md").write_text("\n".join(markdown) + "\n", encoding="utf-8")
    write_projects(out, records, metadata)
    write_charts(out, records, metadata)

    terminal_rows = []
    for lang in sorted(by_lang):
        rows = by_lang[lang]
        speedups = [row["speedup_wall"] for row in rows if row["speedup_wall"] > 0]
        if not speedups:
            continue
        terminal_rows.append(
            [
                lang,
                f"{len({row['corpus'] for row in rows})}",
                f"{statistics.geometric_mean(speedups):.2f}x",
                f"{min(speedups):.2f}x",
                f"{max(speedups):.2f}x",
                f"{statistics.mean(row['rust_wall_ms'] for row in rows if row['speedup_wall'] > 0):.1f}",
                f"{statistics.mean(row['python_wall_ms'] for row in rows if row['speedup_wall'] > 0):.1f}",
            ]
        )
    print()
    print(table(
        ["Language", "Projects", "Geomean", "Min", "Max", "lizardrs ms", "python ms"],
        terminal_rows,
    ))
    print(f"\nGeometric mean wall speedup: {overall_geomean:.2f}x ({valid_cases}/{len(records)} valid cases)")
    charts = f"{out}/speedup-by-language.svg"
    if len(metadata["threads"]) > 2:
        charts += f", {out}/thread-scaling.svg"
    print(
        f"Reports: {out}/summary.md, {out}/summary.csv, {out}/summary.json, "
        f"{out}/projects.md, {out}/projects.csv, {charts}"
    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, default=DEFAULT_MANIFEST)
    parser.add_argument("--lock", type=Path, default=DEFAULT_LOCK)
    parser.add_argument("--corpora-dir", type=Path, default=DEFAULT_CORPORA)
    parser.add_argument("--langs", default=os.environ.get("LANGS", ""))
    parser.add_argument("--repos", default=os.environ.get("REPOS", ""))
    parser.add_argument("--threads", default=os.environ.get("THREADS", "1,2,4,8,16"))
    parser.add_argument("--runs", type=int, default=int(os.environ.get("RUNS", "5")))
    parser.add_argument("--warmup", type=int, default=int(os.environ.get("WARMUP", "1")))
    parser.add_argument("--timeout", type=int, default=int(os.environ.get("COMMAND_TIMEOUT", "60")))
    parser.add_argument("--out", type=Path, default=Path(os.environ.get("OUT", str(DEFAULT_OUT))))
    parser.add_argument("--python", default=os.environ.get("PYTHON"))
    parser.add_argument("--lizardrs-bin", default=os.environ.get("LIZARDRS_BIN"))
    parser.add_argument("--hyperfine", default=os.environ.get("HYPERFINE", "hyperfine"))
    parser.add_argument("--cargo", default=os.environ.get("CARGO", "cargo"))
    parser.add_argument("--parity", action="store_true", help="fail on canonical CSV differences")
    parser.add_argument("--build", action="store_true", help="build release binary first")
    parser.add_argument("--no-build", action="store_true")
    args = parser.parse_args()

    try:
        threads = parse_threads(args.threads)
    except ValueError as error:
        parser.error(str(error))
    if args.runs < 1:
        parser.error("--runs must be positive")
    if args.timeout < 1:
        parser.error("--timeout must be positive")

    python_bin = detect_python(args.python)
    env = make_env()
    version = subprocess.run([python_bin, "-m", "lizard", "--version"], capture_output=True, text=True, env=env)
    if version.returncode != 0:
        print(f"error: original python lizard is not runnable via {python_bin}: {version.stderr.strip()}", file=sys.stderr)
        return 1

    rust_bin = args.lizardrs_bin or str(ROOT / "target/release/lizardrs")
    if args.build or (not args.no_build and not Path(rust_bin).is_file()):
        subprocess.run([args.cargo, "build", "--release", "--bin", "lizardrs"], check=True)
    if not os.access(rust_bin, os.X_OK):
        print(f"error: lizardrs binary not executable: {rust_bin}", file=sys.stderr)
        return 1
    if shutil.which(args.hyperfine) is None:
        print("error: hyperfine is required", file=sys.stderr)
        return 1

    repos = load_manifest(args.manifest)
    pins = load_pins(args.lock)
    wanted_langs = {item for item in args.langs.replace(",", " ").split() if item}
    if "all" in wanted_langs:
        wanted_langs = set()
    wanted_repos = {item for item in args.repos.replace(",", " ").split() if item}
    if "all" in wanted_repos:
        wanted_repos = set()
    selected = [
        repo
        for repo in repos
        if (not wanted_langs or repo["lang"] in wanted_langs)
        and (not wanted_repos or repo["name"] in wanted_repos)
    ]
    if not selected:
        print("error: no corpora selected (run benches/corpora.py fetch first)", file=sys.stderr)
        return 1

    out = args.out
    out.mkdir(parents=True, exist_ok=True)
    timeout_bin = shutil.which("timeout")
    parity_failures = 0
    records: list[dict] = []
    hyperfine_version: str | None = None
    total_cases = len(selected) * len(threads)
    case_index = 0

    print("lizardrs real-world benchmark vs original python lizard")
    print(f"  binary : {rust_bin}")
    print(f"  python : {python_bin} ({version.stdout.strip()})")
    print(f"  corpora: {len(selected)} project(s), {len({repo['lang'] for repo in selected})} language(s)")
    print(f"  threads: {', '.join(str(value) for value in threads)} | runs={args.runs} warmup={args.warmup} timeout={args.timeout}s")
    print()

    for repo in selected:
        lang, name = repo["lang"], repo["name"]
        checkout = args.corpora_dir / lang / name
        if not (checkout / ".git").is_dir():
            print(f"error: corpus not fetched: {checkout}", file=sys.stderr)
            return 1
        pin = pins.get((lang, name))
        if pin:
            actual = subprocess.check_output(["git", "-C", str(checkout), "rev-parse", "HEAD"], text=True).strip()
            if actual != pin:
                print(f"error: {lang}/{name} is at {actual}, expected pinned {pin}", file=sys.stderr)
                return 1
        target = checkout if repo["subdir"] == "." else checkout / repo["subdir"]
        if not target.is_dir():
            print(f"error: configured subdir missing: {target}", file=sys.stderr)
            return 1
        alias = ALIASES.get(lang, lang)

        if args.parity:
            ok, detail = check_parity(rust_bin, python_bin, target, alias, env, timeout_bin, args.timeout)
            print(f"[parity] {lang}/{name}: {'OK' if ok else 'DIFF'} ({detail})")
            if not ok:
                parity_failures += 1

        for thread in threads:
            case_index += 1
            raw_dir = out / "raw" / lang
            raw_dir.mkdir(parents=True, exist_ok=True)
            output_json = raw_dir / f"{name}-t{thread}.json"
            command = hyperfine_command(
                args.hyperfine,
                rust_bin,
                python_bin,
                target,
                alias,
                thread,
                (timeout_bin, args.timeout),
                args.runs,
                args.warmup,
                output_json,
            )
            result = subprocess.run(command, capture_output=True, text=True, env=env)
            if result.returncode != 0:
                print(result.stdout, file=sys.stderr)
                print(result.stderr, file=sys.stderr)
                return 1
            by_name, version = parse_hyperfine_output(output_json)
            if version:
                if hyperfine_version is None:
                    hyperfine_version = version
                elif version != hyperfine_version:
                    print(
                        f"error: mixed hyperfine versions: {hyperfine_version} and {version}",
                        file=sys.stderr,
                    )
                    return 1
            rust = summarize_result(by_name["lizardrs"])
            python = summarize_result(by_name["python-lizard"])
            record = make_record(lang, name, thread, rust, python)
            records.append(record)
            speedup = record["speedup_wall"]
            status = f"{speedup:.2f}x" if speedup > 0 else "n/a"
            print(
                f"[{case_index:>3}/{total_cases}] {lang}/{name} t={thread} "
                f"rust={rust['wall_ms']:.1f}ms python={python['wall_ms']:.1f}ms speedup={status}"
            )

    metadata = {
        "corpora": len(selected),
        "threads": threads,
        "runs": args.runs,
        "warmup": args.warmup,
        "timeout": args.timeout,
        "hyperfine_version": hyperfine_version,
    }
    write_reports(out, records, metadata)
    if parity_failures:
        print(f"error: {parity_failures} corpus(es) failed the parity gate", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
