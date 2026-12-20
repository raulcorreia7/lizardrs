## Summary

Describe the user-visible problem and the focused change.

## Verification

List the commands or tests run and their results:

```sh
cargo test --all-targets
cargo test --all-targets --features ffi
cargo run --release --bin original_suite
python3 scripts/check_release.py
```

## Checklist

- [ ] No new crate dependencies unless explicitly discussed and justified.
- [ ] Layer boundaries in `tests/layer_boundaries.rs` still pass.
- [ ] Compatibility or benchmark evidence is included when behavior or performance changes.
- [ ] User-facing docs or changelog are updated when needed.
- [ ] No unrelated edits or generated artifacts are included.
