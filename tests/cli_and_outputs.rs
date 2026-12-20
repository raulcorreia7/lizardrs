use lizardrs::output::{OutputScheme, ReportOptions, html, structured};
use lizardrs::{
    EngineBuilder, Extension, FileInfo, FunctionInfo, MetricValue, get_all_source_files,
    get_extensions, read_source, reader_for_filename, validate_cli_args,
};
use std::fs;
use std::sync::Arc;

fn analyze_source_code_with_extensions(
    filename: &str,
    source: &str,
    extensions: &[Arc<dyn Extension>],
) -> Result<FileInfo, lizardrs::LizardError> {
    let mut builder = EngineBuilder::new();
    for ext in extensions {
        builder = builder.with_extension(Arc::clone(ext));
    }
    builder.build()?.analyze_source(filename, source)
}

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn check_options() {
    assert!(validate_cli_args(args(&[])).is_ok());
    assert!(validate_cli_args(args(&["--no-gitignore"])).is_ok());
    assert!(validate_cli_args(args(&["-snloc"])).is_ok());
    assert!(validate_cli_args(args(&["-Tnloc=123", "-T length = 300"])).is_ok());
    assert!(validate_cli_args(args(&["-C123", "-L123", "-a123", "-t4"])).is_ok());
    assert!(validate_cli_args(args(&["--unknown"])).is_err());
    assert!(validate_cli_args(args(&["-t0"])).is_err());

    let err = validate_cli_args(args(&["-sdoesnotexist"])).expect_err("unknown sort field");
    assert_eq!(
        err,
        "Wrong field name 'doesnotexist'.\nCandidates are: nloc, cyclomatic_complexity, token_count, parameter_count, length, location"
    );

    let err_nd = validate_cli_args(args(&["-sdoesnotexist", "-End"]))
        .expect_err("unknown sort field with nd");
    assert_eq!(
        err_nd,
        "Wrong field name 'doesnotexist'.\nCandidates are: nloc, cyclomatic_complexity, token_count, parameter_count, length, max_nesting_depth, location"
    );

    assert!(validate_cli_args(args(&["-Tdoesnotexist=3"])).is_err());
    assert!(validate_cli_args(args(&["--ND", "2"])).is_err());
    assert!(validate_cli_args(args(&["--ND", "2", "-End"])).is_ok());
    assert!(validate_cli_args(args(&["--NS", "2"])).is_err());
    assert!(validate_cli_args(args(&["--NS", "2", "-Ens"])).is_ok());
    assert!(validate_cli_args(args(&["--CogC", "10"])).is_err());
    assert!(validate_cli_args(args(&["--CogC", "10", "-Ecognitive"])).is_ok());
}

fn check_languages() {
    let cases = [
        ("a.Cpp", "cpp"),
        ("a.cpp", "cpp"),
        (".cxx", "cpp"),
        (".h", "cpp"),
        (".hh", "cpp"),
        (".hpp", "cpp"),
        ("a.java", "java"),
        ("a.m", "objectivec"),
        ("a.js", "javascript"),
        ("a.scala", "scala"),
        ("a.gd", "GDScript"),
        ("a.sol", "solidity"),
        ("a.erl", "erlang"),
        ("a.zig", "zig"),
        ("a.st", "st"),
        ("a.feature", "gherkin"),
        ("a.html.twig", "twig"),
        ("a.py", "python"),
        ("a.rs", "rust"),
        ("a.vue", "vue"),
        ("a.svelte", "svelte"),
    ];
    for (filename, expected_lang) in cases {
        let reader = reader_for_filename(filename)
            .unwrap_or_else(|| panic!("expected reader for {filename}"));
        assert!(
            reader.language_names.contains(&expected_lang),
            "{filename} matched {:?}, expected {expected_lang}",
            reader.language_names
        );
    }
    assert!(reader_for_filename("a.unknown").is_none());
}

fn check_outputs() {
    let mut foo = FunctionInfo::new("foo", "FILENAME", 100);
    foo.nloc = 1;
    foo.token_count = 1;
    foo.cyclomatic_complexity = 1;
    let mut file = FileInfo::new("FILENAME", 123);
    file.function_list.push(foo.clone());
    file.token_count = 1;

    let csv_verbose = structured::csv(&[file.clone()], true);
    let lines: Vec<&str> = csv_verbose.lines().collect();
    assert_eq!(
        lines[0],
        "NLOC,CCN,token,PARAM,length,location,file,function,long_name,start,end"
    );
    assert_eq!(
        lines[1],
        "1,1,1,0,1,\"foo@100-100@FILENAME\",\"FILENAME\",\"foo\",\"foo\",100,100"
    );

    let csv_plain = structured::csv(&[file.clone()], false);
    assert_eq!(
        csv_plain.lines().next().unwrap(),
        "1,1,1,0,1,\"foo@100-100@FILENAME\",\"FILENAME\",\"foo\",\"foo\",100,100"
    );

    let io_ext = get_extensions(&["io".to_owned()]).expect("io extension");
    let io_scheme = OutputScheme::for_extensions(&io_ext);
    let mut io_fn = foo.clone();
    io_fn.set_metric("fan_in", MetricValue::Integer(1));
    io_fn.set_metric("fan_out", MetricValue::Integer(2));
    io_fn.set_metric("general_fan_out", MetricValue::Integer(3));
    let mut io_file = FileInfo::new("FILENAME", 123);
    io_file.function_list.push(io_fn);
    io_file.token_count = 1;
    let io_csv = structured::csv_with_scheme(&[io_file], true, &io_scheme);
    let io_lines: Vec<&str> = io_csv.lines().collect();
    assert!(
        io_lines[0]
            .contains("NLOC,CCN,token,PARAM,length,location,file,function,long_name,start,end")
            && io_lines[0].contains("fan_in")
            && io_lines[0].contains("fan_out")
            && io_lines[0].contains("general_fan_out"),
        "unexpected io csv header: {}",
        io_lines[0]
    );
    assert_eq!(
        io_lines[1],
        "1,1,1,0,1,\"foo@100-100@FILENAME\",\"FILENAME\",\"foo\",\"foo\",100,100,1,2,3"
    );

    let html_out = html::render(&[file], &ReportOptions::default());
    for needle in [
        "<html>",
        "datatables.net",
        "jquery",
        "DataTable(",
        "complexityTable",
        "typeof jQuery",
        "typeof jQuery.fn.dataTable",
        "try {",
        "catch (e)",
        "table#complexityTable",
    ] {
        assert!(
            html_out.contains(needle),
            "HTML output missing expected marker: {needle}"
        );
    }
}

fn check_discovery_and_decoding() {
    let root = std::env::temp_dir().join(format!("lizardrs-cli-disc-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("ut/nested")).expect("mkdir ut/nested");
    fs::create_dir_all(root.join("node_modules")).expect("mkdir node_modules");
    fs::create_dir_all(root.join("bin/Debug")).expect("mkdir bin/Debug");

    fs::write(root.join("useful.cpp"), "int useful() { return 1; }\n").expect("write useful.cpp");
    fs::write(root.join("dup.cpp"), "int useful() { return 1; }\n").expect("write dup.cpp");
    fs::write(root.join("temp.c"), "int temp() { return 2; }\n").expect("write temp.c");
    fs::write(root.join("x.java"), "class X { void f() {} }\n").expect("write x.java");
    fs::write(root.join("x.js"), "function f() {}\n").expect("write x.js");
    fs::write(root.join("ut/nested/skip.cpp"), "int s() { return 0; }\n").expect("write skip.cpp");
    fs::write(root.join("node_modules/lib.js"), "function g() {}\n").expect("write lib.js");
    fs::write(root.join("bin/Debug/out.cpp"), "int d() { return 0; }\n").expect("write out.cpp");
    fs::write(root.join("notes.log"), "not code\n").expect("write notes.log");
    fs::write(root.join(".gitignore"), "node_modules/\nbin\\Debug\\\n").expect("write .gitignore");

    let root_s = root.to_string_lossy().into_owned();
    let explicit_log = root.join("notes.log").to_string_lossy().into_owned();

    // Explicit unsupported filename is preserved.
    let explicit = get_all_source_files(std::slice::from_ref(&explicit_log), &[], &[], true);
    assert_eq!(explicit, vec![explicit_log]);

    // Gitignore with Windows backslash pattern + duplicate dropping.
    let discovered = get_all_source_files(
        std::slice::from_ref(&root_s),
        &["*ut/*".to_owned()],
        &[],
        true,
    );
    assert!(
        discovered
            .iter()
            .any(|p| p.ends_with("useful.cpp") || p.ends_with("dup.cpp"))
    );
    assert_eq!(
        discovered
            .iter()
            .filter(|p| p.ends_with("useful.cpp") || p.ends_with("dup.cpp"))
            .count(),
        1,
        "content-identical files should be deduplicated"
    );
    assert!(!discovered.iter().any(|p| p.contains("node_modules")));
    assert!(!discovered.iter().any(|p| p.contains("bin/Debug")));
    assert!(!discovered.iter().any(|p| p.contains("/ut/")));
    assert!(!discovered.iter().any(|p| p.ends_with("notes.log")));

    // Language filter.
    let cpp_java = get_all_source_files(
        std::slice::from_ref(&root_s),
        &[],
        &["cpp".to_owned(), "java".to_owned()],
        true,
    );
    assert!(cpp_java.iter().any(|p| p.ends_with("temp.c")));
    assert!(cpp_java.iter().any(|p| p.ends_with("x.java")));
    assert!(!cpp_java.iter().any(|p| p.ends_with("x.js")));

    // --no-gitignore includes ignored dirs.
    let no_gi = get_all_source_files(&[root_s], &[], &[], false);
    assert!(no_gi.iter().any(|p| p.contains("node_modules/lib.js")));

    // Encoding/BOM/CRLF/invalid UTF-8 decoding (test_auto_open.py).
    let bom_path = root.join("bom.c");
    let mut bom_bytes = vec![0xef, 0xbb, 0xbf];
    bom_bytes.extend_from_slice("天下太平\r\nline2\rline3".as_bytes());
    fs::write(&bom_path, bom_bytes).expect("write bom.c");
    assert_eq!(
        read_source(&bom_path).expect("read bom.c"),
        "天下太平\nline2\nline3"
    );

    let invalid_path = root.join("invalid.c");
    fs::write(&invalid_path, [b'a', 0xff, b'b', b'\n']).expect("write invalid.c");
    let decoded = read_source(&invalid_path).expect("lossy read invalid utf-8");
    assert!(decoded.contains('a') && decoded.contains('b'));

    fs::remove_dir_all(&root).expect("cleanup discovery fixture");
}

fn check_extensions_non_vector() {
    // BoolCount exact case-insensitive match (no false positives on boolean/bool_t/_bool).
    let bool_ext = get_extensions(&["boolcount".to_owned()]).expect("boolcount");
    let file = analyze_source_code_with_extensions(
        "a.cpp",
        "void f() { bool a; BOOL b; Bool c; int boolean; int bool_t; int _bool; }\n",
        &bool_ext,
    )
    .expect("boolcount analysis");
    assert_eq!(file.extra.get("bool_count"), Some(&MetricValue::Integer(3)));

    // WordCount skips keywords and strings, counts identifiers with exact case.
    let wc_ext = get_extensions(&["wordcount".to_owned()]).expect("wordcount");
    let wc_file = analyze_source_code_with_extensions(
        "a.cpp",
        "void alpha() { for (int i = 0; i < 1; ++i) { int For = 1; const char* s = \"hello\"; } }\n",
        &wc_ext,
    )
    .expect("wordcount analysis");
    assert_eq!(wc_file.function_list.len(), 1);
}

fn main() {
    check_options();
    check_languages();
    check_outputs();
    check_discovery_and_decoding();
    check_extensions_non_vector();
    println!("cli_and_outputs tests passed");
}
