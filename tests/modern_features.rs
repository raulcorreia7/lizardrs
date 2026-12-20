use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use lizardrs::cache::AnalysisCache;
use lizardrs::config::{CustomBlockStyle, CustomLanguageRule, ProjectConfig, ThresholdPreset};
use lizardrs::engine::EngineBuilder;
use lizardrs::git_diff::parse_unified_diff;
use lizardrs::output::modern::{json_report, sarif_report};

fn check_per_language_presets() {
    let lizard_cfg = ProjectConfig::with_preset(ThresholdPreset::Lizard);
    let rust_lizard = lizard_cfg.thresholds_for_languages(&["rust".to_owned()]);
    assert_eq!(rust_lizard.ccn, 15);
    assert_eq!(rust_lizard.nloc, 1000);
    assert_eq!(rust_lizard.params, 100);

    let rec_cfg = ProjectConfig::with_preset(ThresholdPreset::Recommended);
    let rust_rec = rec_cfg.thresholds_for_languages(&["rust".to_owned()]);
    assert_eq!(rust_rec.ccn, 12);
    assert_eq!(rust_rec.params, 7);
    assert_eq!(rust_rec.cognitive, 15);

    let py_rec = rec_cfg.thresholds_for_languages(&["python".to_owned()]);
    assert_eq!(py_rec.ccn, 10);
    assert_eq!(py_rec.params, 5);

    let js_rec = rec_cfg.thresholds_for_languages(&["javascript".to_owned()]);
    assert_eq!(js_rec.ccn, 10);
    assert_eq!(js_rec.params, 4);
}

fn check_toml_config_and_custom_languages() {
    let toml = r#"
preset = "recommended"
exclude = ["*/generated/*"]

[defaults]
ccn = 11

[languages.rust]
ccn = 9
params = 5

[[custom_languages]]
name = "mini"
extensions = ["mini"]
function_keyword = "func"
conditions = ["if", "while", "and", "or"]
block_style = "brace"
c_comments = true

[[custom_languages]]
name = "pymini"
extensions = ["pymini"]
function_keyword = "def"
conditions = ["if", "elif", "for"]
block_style = "indent"
c_comments = false
hash_comments = true
"#;
    let config = ProjectConfig::parse_toml(toml).expect("valid TOML config");
    assert_eq!(config.preset, ThresholdPreset::Recommended);
    assert_eq!(config.exclude_patterns, vec!["*/generated/*".to_owned()]);
    assert_eq!(
        config.thresholds_for_languages(&["rust".to_owned()]).ccn,
        9
    );
    assert_eq!(
        config.thresholds_for_languages(&["rust".to_owned()]).params,
        5
    );
    assert_eq!(
        config.thresholds_for_languages(&["unknown".to_owned()]).ccn,
        11
    );

    let engine = EngineBuilder::new()
        .config(config)
        .build()
        .expect("build engine");

    let mini_code = "func compute(a, b) {\n    if (a and b) {\n        while (a) { a = a - 1; }\n    }\n}\n";
    let mini_res = engine
        .analyze_source("sample.mini", mini_code)
        .expect("analyze custom brace language");
    assert_eq!(mini_res.function_list.len(), 1);
    assert_eq!(mini_res.function_list[0].name, "compute");
    assert_eq!(mini_res.function_list[0].cyclomatic_complexity, 4);
    assert_eq!(mini_res.function_list[0].parameter_count(), 2);

    let pymini_code = "def walk(x):\n    if x:\n        for y:\n            pass\n";
    let pymini_res = engine
        .analyze_source("sample.pymini", pymini_code)
        .expect("analyze custom indent language");
    assert_eq!(pymini_res.function_list.len(), 1);
    assert_eq!(pymini_res.function_list[0].name, "walk");
    assert_eq!(pymini_res.function_list[0].cyclomatic_complexity, 3);
}

fn check_json_and_sarif_outputs() {
    let engine = EngineBuilder::new()
        .preset(ThresholdPreset::Recommended)
        .extension_name("cognitive")
        .build()
        .expect("build engine");
    let code = "int hot(int a, int b, int c, int d, int e, int f, int g) {\n    if (a && b || c) {\n        if (d) { return 1; }\n    }\n    return 0;\n}\n";
    let file = engine
        .analyze_source("src/hot.c", code)
        .expect("analyze C file");
    let files = vec![file];
    let cli_overrides = BTreeMap::new();

    let json = json_report(&files, engine.config(), &cli_overrides);
    assert!(json.contains("\"schema_version\": \"1.0\""));
    assert!(json.contains("\"preset\": \"recommended\""));
    assert!(json.contains("\"name\": \"hot\""));
    assert!(json.contains("\"cognitive_complexity\":"));
    assert!(json.contains("\"warnings\": [{\"metric\": \"parameter_count\", \"actual\": 7, \"limit\": 6}]"));

    let sarif = sarif_report(&files, engine.config(), &cli_overrides);
    assert!(sarif.contains("\"version\": \"2.1.0\""));
    assert!(sarif.contains("\"ruleId\": \"lizard/parameter_count\""));
    assert!(sarif.contains("\"uri\": \"src/hot.c\""));
    assert!(sarif.contains("\"startLine\": 1"));
}

fn check_git_diff_hunk_filtering() {
    let diff = "\
diff --git a/src/demo.c b/src/demo.c
index 1111111..2222222 100644
--- a/src/demo.c
+++ b/src/demo.c
@@ -12,0 +13,3 @@
+int touched_line = 1;
";
    let sel = parse_unified_diff(diff, Path::new("."));
    assert_eq!(sel.file_paths(), vec!["src/demo.c".to_owned()]);
    assert!(!sel.function_touches_diff("src/demo.c", 1, 10));
    assert!(sel.function_touches_diff("src/demo.c", 10, 20));
    assert!(!sel.function_touches_diff("src/demo.c", 21, 30));
}

fn check_persistent_analysis_cache() {
    let tmp = std::env::temp_dir().join(format!("lizardrs-cache-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("create tmp dir");
    let src_file = tmp.join("cached.c");
    fs::write(
        &src_file,
        "int alpha(int x) {\n    if (x > 0) return x;\n    return -x;\n}\n",
    )
    .expect("write C fixture");
    let cache_dir = tmp.join("cache");

    let engine = EngineBuilder::new()
        .cache_dir(&cache_dir)
        .threads(2)
        .build()
        .expect("build cached engine");
    let paths = vec![src_file.to_string_lossy().into_owned()];
    let first = engine.analyze_paths(&paths);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].function_list.len(), 1);
    assert_eq!(first[0].function_list[0].name, "alpha");
    assert_eq!(first[0].function_list[0].cyclomatic_complexity, 2);

    // Second run must hit packed single-file cache via (size, mtime_ns) and return identical metrics.
    let cache = AnalysisCache::open(&cache_dir, &[]).expect("open cache");
    let (size, mtime_ns) = lizardrs::cache::file_stat(&src_file).expect("stat fixture");
    let (cached_hit, _) = cache
        .lookup_by_stat(&paths[0], size, mtime_ns)
        .expect("packed cache entry must exist after first run");
    assert_eq!(cached_hit.nloc, first[0].nloc);
    assert_eq!(cached_hit.token_count, first[0].token_count);
    assert_eq!(cached_hit.function_list.len(), 1);
    assert_eq!(cached_hit.function_list[0].name, "alpha");
    assert_eq!(cached_hit.function_list[0].cyclomatic_complexity, 2);

    let second = engine.analyze_paths(&paths);
    assert_eq!(second[0].function_list[0].name, first[0].function_list[0].name);
    assert_eq!(second[0].nloc, first[0].nloc);

    let _ = fs::remove_dir_all(&tmp);
}

fn check_custom_rule_builder() {
    let engine = EngineBuilder::new()
        .custom_language(CustomLanguageRule {
            name: "toy".to_owned(),
            extensions: vec!["toy".to_owned()],
            conditions: vec!["if".to_owned(), "loop".to_owned()],
            case_insensitive: false,
            c_comments: true,
            hash_comments: false,
            function_keyword: "fn".to_owned(),
            block_style: CustomBlockStyle::Brace,
        })
        .build()
        .expect("build engine");
    let res = engine
        .analyze_source("a.toy", "fn go(a) { if (a) { loop { break; } } }\n")
        .expect("analyze toy");
    assert_eq!(res.function_list[0].name, "go");
    assert_eq!(res.function_list[0].cyclomatic_complexity, 3);
}

fn main() {
    check_per_language_presets();
    check_toml_config_and_custom_languages();
    check_json_and_sarif_outputs();
    check_git_diff_hunk_filtering();
    check_persistent_analysis_cache();
    check_custom_rule_builder();
    println!("modern_features tests passed");
}
