# Repository guidance

- For technical prose, load the `technical-writing` skill first, then
  `clear-writing` for the final pass and the matching document-type skill
  (`docs`, `diagrams`).
- Benchmark figures come from hyperfine summary output. Regenerate reports and
  charts with `python3 benches/realworld.py ...` or
  `python3 benches/charts.py --results benches/results/<suite>` instead of
  editing generated files by hand.
- Keep generated reports under `benches/results/` as the source of truth for
  measured numbers, and link them from guides instead of copying full tables.
