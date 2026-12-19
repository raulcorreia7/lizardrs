"""Convert captured Python results into a Rust-readable TSV vector file."""

import json
import os
import sys


def _hex(value):
    return value.encode("utf-8").hex()


def main():
    source = sys.argv[1]
    destination = sys.argv[2]
    with open(source, encoding="utf-8") as input_file:
        records = json.load(input_file)
    count = 0
    errors = 0
    with open(destination, "w", encoding="utf-8") as output:
        for record in records:
            if "error" in record or "expected" not in record:
                errors += 1
                continue
            if any(name.startswith("custom:") for name in record["extensions"]):
                errors += 1
                continue
            fields = [
                _hex(record["filename"]),
                _hex(record["source"]),
                _hex(",".join(record["extensions"])),
                _hex(record["expected"]),
                _hex("\x1f".join(record["tests"])),
            ]
            output.write("\t".join(fields) + "\n")
            count += 1
    print(f"vectors={count} skipped_errors_or_custom={errors}")


if __name__ == "__main__":
    main()
