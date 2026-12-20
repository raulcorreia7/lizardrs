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

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_MANIFEST = ROOT / "benches" / "corpora.toml"
DEFAULT_LOCK = ROOT / "benches" / "corpora.lock"
DEFAULT_CORPORA = ROOT / "benches" / "corpora"
DEFAULT_OUT = ROOT / "benches" / "results" / "realworld"
METRICS = "time_wall_clock:ms,time_cpu:ms,time_user:ms,time_system:ms,memory_peak_resident:MiB"
ALIASES = {"c": "cpp", "objc": "objectivec"}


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


def summarize_result(result: dict) -> dict[str, float | int]:
    measurements = result.get("measurements", [])
    valid = [item for item in measurements if item.get("exit_code", 0) == 0]

    def mean(metric: str) -> float:
        values = [item[metric]["value"] for item in valid if metric in item]
        return sum(values) / len(values) if values else 0.0

    return {
        "wall_ms": mean("time_wall_clock") * 1000.0,
        "cpu_ms": mean("time_cpu") * 1000.0,
        "user_ms": mean("time_user") * 1000.0,
        "system_ms": mean("time_system") * 1000.0,
        "rss_mib": mean("memory_peak_resident") / (1024.0 * 1024.0),
        "failed": len(measurements) - len(valid),
    }


def parse_hyperfine_output(path: Path) -> dict[str, dict]:
    with path.open(encoding="utf-8") as handle:
        data = json.load(handle)
    return {result.get("name"): result for result in data.get("results", [])}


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
        writer = csv.DictWriter(handle, fieldnames=fields)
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
        f"| Corpora | {metadata.get('corpora', len(grouped))} projects / {len({row['language'] for row in rows})} languages |",
        f"| Threads | {', '.join(str(value) for value in metadata.get('threads', []))} |",
        f"| Runs / warmup | {metadata.get('runs', 0)} / {metadata.get('warmup', 0)} |",
        f"| Command timeout | {metadata.get('timeout', 0)} s |",
        f"| Valid cases | {valid_cases} / {len(records)} |",
        f"| Failed command samples (rust/python) | {failed_rust} / {failed_python} |",
        f"| Overall geometric mean wall speedup | {overall_geomean:.2f}x |",
        "",
        "One row per project. Wall times are arithmetic means over valid thread cases; "
        "CPU ratio is mean Python CPU divided by mean lizardrs CPU; RSS ratio is mean "
        "lizardrs RSS divided by mean Python RSS. Per-case details remain in "
        "[summary.md](summary.md), [summary.csv](summary.csv), and [summary.json](summary.json).",
        "",
        "| Language | Project | Threads | Valid | lizardrs wall (ms) | Python wall (ms) | Geomean speedup | Speedup by thread | CPU ratio | RSS ratio | Failed (R/P) |",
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
    fields = [
        "language",
        "corpus",
        "threads",
        "rust_wall_ms",
        "rust_cpu_ms",
        "rust_user_ms",
        "rust_system_ms",
        "rust_rss_mib",
        "python_wall_ms",
        "python_cpu_ms",
        "python_user_ms",
        "python_system_ms",
        "python_rss_mib",
        "rust_failed",
        "python_failed",
        "speedup_wall",
    ]
    with (out / "summary.json").open("w", encoding="utf-8") as handle:
        json.dump({"metadata": metadata, "records": records}, handle, indent=2, sort_keys=True)
        handle.write("\n")
    with (out / "summary.csv").open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=fields)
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
        f"| Corpora | {metadata['corpora']} projects / {len(by_lang)} languages |",
        f"| Threads | {', '.join(str(value) for value in metadata['threads'])} |",
        f"| Runs / warmup | {metadata['runs']} / {metadata['warmup']} |",
        f"| Command timeout | {metadata['timeout']} s |",
        f"| Valid cases | {valid_cases} / {len(records)} |",
        f"| Failed command samples (rust/python) | {failed_rust} / {failed_python} |",
        f"| Overall geometric mean wall speedup | {overall_geomean:.2f}x |",
        "",
        "Per-project results: [projects.md](projects.md) ([projects.csv](projects.csv))",
        "",
        "## By language",
        "",
        "| Language | Projects | Cases | Geomean speedup | Min | Max | lizardrs wall (ms) | Python wall (ms) | CPU ratio | RSS ratio |",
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
            "| Language | Corpus | Threads | lizardrs wall (ms) | Python wall (ms) | Speedup | lizardrs CPU (ms) | Python CPU (ms) | lizardrs RSS (MiB) | Python RSS (MiB) | Failed (R/P) |",
            "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
        ]
    )
    for record in records:
        speedup = f"{record['speedup_wall']:.2f}x" if record["speedup_wall"] > 0 else "n/a"
        markdown.append(
            f"| {record['language']} | {record['corpus']} | {record['threads']} | "
            f"{record['rust_wall_ms']:.3f} | {record['python_wall_ms']:.3f} | {speedup} | "
            f"{record['rust_cpu_ms']:.3f} | {record['python_cpu_ms']:.3f} | "
            f"{record['rust_rss_mib']:.2f} | {record['python_rss_mib']:.2f} | "
            f"{record['rust_failed']}/{record['python_failed']} |"
        )
    (out / "summary.md").write_text("\n".join(markdown) + "\n", encoding="utf-8")
    write_projects(out, records, metadata)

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
    print(f"\nOverall geometric mean wall speedup: {overall_geomean:.2f}x ({valid_cases}/{len(records)} valid cases)")
    print(
        f"Reports: {out}/summary.md, {out}/summary.csv, {out}/summary.json, "
        f"{out}/projects.md, {out}/projects.csv"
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
            by_name = parse_hyperfine_output(output_json)
            rust = summarize_result(by_name["lizardrs"])
            python = summarize_result(by_name["python-lizard"])
            speedup = (
                python["wall_ms"] / rust["wall_ms"]
                if rust["wall_ms"] and python["wall_ms"] and not rust["failed"] and not python["failed"]
                else 0.0
            )
            records.append(
                {
                    "language": lang,
                    "corpus": f"{lang}/{name}",
                    "threads": thread,
                    "rust_wall_ms": rust["wall_ms"],
                    "rust_cpu_ms": rust["cpu_ms"],
                    "rust_user_ms": rust["user_ms"],
                    "rust_system_ms": rust["system_ms"],
                    "rust_rss_mib": rust["rss_mib"],
                    "python_wall_ms": python["wall_ms"],
                    "python_cpu_ms": python["cpu_ms"],
                    "python_user_ms": python["user_ms"],
                    "python_system_ms": python["system_ms"],
                    "python_rss_mib": python["rss_mib"],
                    "rust_failed": rust["failed"],
                    "python_failed": python["failed"],
                    "speedup_wall": speedup,
                }
            )
            status = f"{speedup:.2f}x" if speedup > 0 else "n/a"
            print(
                f"[{case_index:>3}/{total_cases}] {lang}/{name} t={thread} "
                f"rust={rust['wall_ms']:.1f}ms python={python['wall_ms']:.1f}ms speedup={status}"
            )

    write_reports(
        out,
        records,
        {
            "corpora": len(selected),
            "threads": threads,
            "runs": args.runs,
            "warmup": args.warmup,
            "timeout": args.timeout,
        },
    )
    if parity_failures:
        print(f"error: {parity_failures} corpus(es) failed the parity gate", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
