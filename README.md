# lizardrs

`lizardrs` is a Rust reimplementation of the Python **lizard 1.26.2** complexity analyzer in `../lizard`. It is an incremental rewrite: the full compatibility target is defined in [DESIGN.md](DESIGN.md), and a reader or extension is supported only after its compatibility slice passes.

The crate uses the Rust standard library only. BLAZE is the build and validation tool; do not substitute plain Cargo or `rustc` commands.

## Build and verify

```sh
blaze check
blaze build
blaze test
blaze run -- --help
```

Run the CLI through BLAZE:

```sh
blaze run -- [options] [PATH or FILE] [PATH] ...
```

Examples:

```sh
blaze run -- -C 10 src
blaze run -- --csv -V src > report.csv
blaze run -- --checkstyle src > checkstyle.xml
```

With no path, the CLI analyzes the current directory. Use `-l` to select languages, `-x` for exclusion patterns, and `--no-gitignore` to disable ignore-file filtering. See `DESIGN.md` for the complete flag, threshold, output, and exit-code contract.

## Scope

The target includes all readers, core metrics, duplicate detection, extensions, discovery rules, and text/XML/CSV/HTML/Checkstyle reports provided by the reference. The inherited partial Rust sources are inputs to audit and reorganize, not evidence of completed parity.

For a reference comparison, run the Python tool from `../lizard` with the same arguments and compare normalized metrics and reports as described in `DESIGN.md`.
