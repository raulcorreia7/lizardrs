use lizardrs::{BENCHMARK_CSV_HEADER as CSV_HEADER, BenchmarkConfig, run_benchmark as run};
use std::env;
use std::fs;
use std::process;

fn main() {
    let root = env::temp_dir().join(format!("lizardrs-benchmark-{}", process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create benchmark fixture");
    fs::write(root.join("a.c"), "int a(void) { return 1; }\n").expect("write C fixture");
    fs::write(root.join("b.rs"), "fn b() { let value = 1; }\n").expect("write Rust fixture");

    let config = BenchmarkConfig {
        paths: vec![root.to_string_lossy().into_owned()],
        iterations: 3,
        warmup: 1,
        profile: true,
        ..BenchmarkConfig::default()
    };
    let result = run(config).expect("run library benchmark");
    assert_eq!(result.files, 2);
    assert_eq!(result.functions, 2);
    assert!(result.bytes > 0);
    assert!(result.nloc > 0);
    assert!(result.tokens > 0);
    assert_eq!(result.samples_ns.len(), 3);
    assert!(result.min_ns() <= result.max_ns());

    let csv = result.to_csv("fixture");
    assert!(csv.starts_with(CSV_HEADER));
    assert!(csv.contains("fixture,ms,"));
    assert!(
        run(BenchmarkConfig {
            iterations: 0,
            ..BenchmarkConfig::default()
        })
        .is_err()
    );

    fs::remove_dir_all(&root).expect("remove benchmark fixture");
    println!("benchmark tests passed");
}
