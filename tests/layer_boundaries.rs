//! Automated architectural layer boundary enforcement.
//!
//! Verifies the strict acyclic dependency DAG documented in `ARCHITECTURE.md`:
//!   L0 core           -> core only
//!   L1 lex            -> core, lex
//!   L2a domain/context -> core, lex
//!   L2b domain/ext    -> core, lex, domain::context, domain::ext
//!   L2c domain/lang   -> core, lex, domain::context, domain::lang
//!   L3 runtime        -> core, lex, domain, runtime
//!   L4 surface/output -> core, domain::ext, runtime::engine (ScanReport only), surface::output
//!   L4 surface/*      -> core, domain, runtime, surface::output (no lex/lang internals; no lateral cli/bench/ffi)

use std::fs;
use std::path::{Path, PathBuf};

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn layer_of(rel: &str) -> Option<&'static str> {
    if rel.starts_with("core/") {
        Some("L0:core")
    } else if rel.starts_with("lex/") {
        Some("L1:lex")
    } else if rel == "domain/context.rs" {
        Some("L2a:context")
    } else if rel.starts_with("domain/ext/") {
        Some("L2b:ext")
    } else if rel.starts_with("domain/lang/") {
        Some("L2c:lang")
    } else if rel == "domain/mod.rs" {
        Some("L2:mod")
    } else if rel.starts_with("runtime/") {
        Some("L3:runtime")
    } else if rel.starts_with("surface/output/") {
        Some("L4:output")
    } else if rel.starts_with("surface/") {
        Some("L4:surface")
    } else {
        None
    }
}

fn extract_crate_targets(source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (idx, raw_line) in source.lines().enumerate() {
        let line = raw_line.trim();
        if line.starts_with("//") {
            continue;
        }
        let mut cursor = line;
        while let Some(pos) = cursor.find("crate::") {
            let after = &cursor[pos + "crate::".len()..];
            let end = after
                .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == ':'))
                .unwrap_or(after.len());
            let target = after[..end].trim_end_matches(':');
            if !target.is_empty() {
                found.push((idx + 1, target.to_owned()));
            }
            cursor = &after[end..];
        }
    }
    found
}

fn is_allowed(layer: &str, target: &str) -> bool {
    match layer {
        "L0:core" => target.starts_with("core"),
        "L1:lex" => target.starts_with("core") || target.starts_with("lex"),
        "L2a:context" => target.starts_with("core") || target.starts_with("lex"),
        "L2b:ext" => {
            target.starts_with("core")
                || target.starts_with("lex")
                || target.starts_with("domain::context")
                || target.starts_with("domain::ext")
        }
        "L2c:lang" => {
            target.starts_with("core")
                || target.starts_with("lex")
                || target.starts_with("domain::context")
                || target.starts_with("domain::lang")
        }
        "L2:mod" => target.starts_with("domain"),
        "L3:runtime" => {
            target.starts_with("core")
                || target.starts_with("lex")
                || target.starts_with("domain")
                || target.starts_with("runtime")
        }
        "L4:output" => {
            target.starts_with("core")
                || target.starts_with("domain::ext")
                || target.starts_with("runtime::engine")
                || target.starts_with("surface::output")
        }
        "L4:surface" => {
            target.starts_with("core")
                || target.starts_with("domain::ext")
                || target.starts_with("domain::lang")
                || target.starts_with("runtime")
                || target.starts_with("surface::output")
        }
        _ => true,
    }
}

fn main() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src_dir = manifest_dir.join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);
    assert!(!files.is_empty(), "expected source files under src/");

    let mut violations = Vec::new();
    let mut checked = 0_usize;

    for file in &files {
        let rel = file
            .strip_prefix(&src_dir)
            .expect("relative src path")
            .to_string_lossy()
            .replace('\\', "/");
        let Some(layer) = layer_of(&rel) else {
            continue;
        };
        checked += 1;
        let source = fs::read_to_string(file).expect("read source file");
        for (line_no, target) in extract_crate_targets(&source) {
            if !is_allowed(layer, &target) {
                violations.push(format!(
                    "src/{rel}:{line_no} [{layer}] forbids import `crate::{target}`"
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Architectural layer boundary violations ({}):\n{}",
        violations.len(),
        violations.join("\n")
    );
    println!("layer_boundaries passed ({checked} source files verified across L0-L4)");
}
