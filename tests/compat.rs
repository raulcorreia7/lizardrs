use lizardrs::output::ReportOptions;
use lizardrs::{
    Engine, EngineBuilder, FileInfo, LizardError, ScanRequest, detect_duplicates,
    detect_duplicates_with_threshold, get_all_source_files,
};
use std::collections::BTreeMap;

fn analyze_source_code(filename: &str, code: &str) -> Result<FileInfo, LizardError> {
    Engine::default().analyze_source(filename, code)
}

fn main() {
    let c = analyze_source_code(
        "sample.c",
        concat!(
            "int add(int a, int b) {\n",
            "  if (a > b && b) {\n",
            "    return a;\n",
            "  }\n",
            "  return b;\n",
            "}\n",
            "// comment\n",
            "int main() { return add(1, 2); }\n",
        ),
    )
    .expect("C analysis should succeed");
    let add = c
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("C add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (6, 3, 26, 2, 6)
    );
    assert_eq!(add.long_name, "add( int a , int b)");

    let rust = analyze_source_code(
        "sample.rs",
        concat!(
            "fn add(a: i32, b: i32) -> i32 {\n",
            "    if a > b && b > 0 { return a; }\n",
            "    b\n",
            "}\n",
            "fn main() { println!(\"{}\", add(1, 2)); }\n",
        ),
    )
    .expect("Rust analysis should succeed");
    assert_eq!(rust.function_list.len(), 2);
    let add = rust
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("Rust add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (4, 3, 29, 2, 4)
    );
    assert_eq!(add.long_name, "add a : i32 , b : i32");

    let python = analyze_source_code(
        "sample.py",
        concat!(
            "def add(a, b=1):\n",
            "    if a > b and b:\n",
            "        return a\n",
            "    return b\n",
            "\n",
            "def main():\n",
            "    return add(1, 2)\n",
        ),
    )
    .expect("Python analysis should succeed");
    let add = python
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("Python add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (4, 3, 20, 2, 4)
    );
    assert_eq!(add.long_name, "add( a , b = 1 )");
    let main = python
        .function_list
        .iter()
        .find(|function| function.name == "main")
        .expect("Python main function");
    assert_eq!(
        (main.nloc, main.token_count, main.start_line, main.end_line),
        (2, 11, 6, 7)
    );
    assert_eq!(main.long_name, "main( )");

    for (filename, source, add_tokens, main_tokens) in [
        (
            "sample.js",
            concat!(
                "function add(a, b) {\n",
                "  if (a > b && b) {\n",
                "    return a;\n",
                "  }\n",
                "  return b;\n",
                "}\n",
                "function main() { return add(1, 2); }\n",
            ),
            23,
            12,
        ),
        (
            "sample.ts",
            concat!(
                "function add(a: number, b: number): number {\n",
                "  if (a > b && b > 0) {\n",
                "    return a;\n",
                "  }\n",
                "  return b;\n",
                "}\n",
                "function main(): void { add(1, 2); }\n",
            ),
            31,
            13,
        ),
        (
            "sample.tsx",
            concat!(
                "function add(a: number, b: number): number {\n",
                "  if (a > b && b > 0) {\n",
                "    return a;\n",
                "  }\n",
                "  return b;\n",
                "}\n",
                "function main(): void { add(1, 2); }\n",
            ),
            31,
            13,
        ),
    ] {
        let file = analyze_source_code(filename, source).expect("JS/TS analysis should succeed");
        assert_eq!(file.function_list.len(), 2);
        let add = file
            .function_list
            .iter()
            .find(|function| function.name == "add")
            .expect("JS/TS add function");
        assert_eq!(
            (
                add.nloc,
                add.cyclomatic_complexity,
                add.token_count,
                add.parameter_count(),
                add.length(),
            ),
            (6, 3, add_tokens, 2, 6)
        );
        assert_eq!(add.long_name, "add ( a , b )");
        let main = file
            .function_list
            .iter()
            .find(|function| function.name == "main")
            .expect("JS/TS main function");
        assert_eq!(
            (main.nloc, main.token_count, main.start_line, main.end_line),
            (1, main_tokens, 7, 7)
        );
        assert_eq!(main.long_name, "main ( )");
    }

    for (filename, source, add_tokens, function_count) in [
        (
            "arrow.js",
            concat!(
                "const add = (a, b) => {\n",
                "  if (a > b && b) {\n",
                "    return a;\n",
                "  }\n",
                "  return b;\n",
                "};\n",
                "const main = () => add(1, 2);\n",
                "const inc = x => x + 1;\n",
            ),
            24,
            3,
        ),
        (
            "arrow.ts",
            concat!(
                "const add = (a: number, b: number): number => {\n",
                "  if (a > b && b > 0) {\n",
                "    return a;\n",
                "  }\n",
                "  return b;\n",
                "};\n",
                "const main = () => add(1, 2);\n",
            ),
            32,
            2,
        ),
    ] {
        let file = analyze_source_code(filename, source).expect("arrow analysis should succeed");
        assert_eq!(file.function_list.len(), function_count);
        let add = file
            .function_list
            .iter()
            .find(|function| function.name == "add")
            .expect("arrow add function");
        assert_eq!(
            (
                add.nloc,
                add.cyclomatic_complexity,
                add.token_count,
                add.parameter_count(),
                add.length(),
            ),
            (6, 3, add_tokens, 2, 6)
        );
        assert_eq!(add.long_name, "add ( a , b )");
        let main = file
            .function_list
            .iter()
            .find(|function| function.name == "main")
            .expect("arrow main function");
        assert_eq!(
            (
                main.nloc,
                main.cyclomatic_complexity,
                main.token_count,
                main.parameter_count()
            ),
            (1, 1, 10, 0)
        );
        assert_eq!(main.long_name, "main ( )");
        if filename == "arrow.js" {
            let inc = file
                .function_list
                .iter()
                .find(|function| function.name == "inc")
                .expect("single-parameter arrow");
            assert_eq!(
                (
                    inc.nloc,
                    inc.cyclomatic_complexity,
                    inc.token_count,
                    inc.parameter_count()
                ),
                (1, 1, 4, 1)
            );
            assert_eq!(inc.long_name, "inc");
        }
    }

    let labels = analyze_source_code("labels.js", "const x = [() => { a: 1 }];\n")
        .expect("anonymous arrow analysis should succeed");
    let callback = labels
        .function_list
        .iter()
        .find(|function| function.name == "(anonymous)")
        .expect("anonymous arrow function");
    assert_eq!(
        (
            callback.nloc,
            callback.cyclomatic_complexity,
            callback.token_count
        ),
        (1, 1, 5)
    );

    for (source, expected_name, expected_tokens) in [
        ("x=>x;\n", "(anonymous)", 2),
        ("x=>x\n", "(anonymous)", 1),
        ("const f=async x=>x;\n", "f", 2),
        ("const f=foo && x=>x;\n", "f", 2),
        ("const f=foo(x) && x=>x;\n", "(anonymous)", 2),
        ("const f=x=>y=>y;\n", "f", 4),
        ("foo(x=>x);\n", "(anonymous)", 2),
    ] {
        let file = analyze_source_code("arrow.ts", source)
            .expect("single-parameter arrow analysis should succeed");
        assert_eq!(file.function_list.len(), 1, "source: {source}");
        let function = &file.function_list[0];
        assert_eq!(function.name, expected_name, "source: {source}");
        assert_eq!(function.token_count, expected_tokens, "source: {source}");
        assert_eq!(function.full_parameters.len(), 1, "source: {source}");
        assert_eq!(function.full_parameters[0], "x", "source: {source}");
    }

    for (filename, source, add_tokens) in [
        (
            "sample.swift",
            concat!(
                "func add(a: Int, b: Int) -> Int {\n",
                "  if a > b && b > 0 {\n",
                "    return a\n",
                "  }\n",
                "  return b\n",
                "}\n",
                "func main() -> Void {\n",
                "  add(1, 2)\n",
                "}\n",
            ),
            29,
        ),
        (
            "sample.kt",
            concat!(
                "fun add(a: Int, b: Int): Int {\n",
                "    if (a > b && b > 0) {\n",
                "        return a\n",
                "    }\n",
                "    return b\n",
                "}\n",
                "fun main(): Unit {\n",
                "    add(1, 2)\n",
                "}\n",
            ),
            31,
        ),
    ] {
        let file =
            analyze_source_code(filename, source).expect("Swift/Kotlin analysis should succeed");
        assert_eq!(file.function_list.len(), 2);
        let add = file
            .function_list
            .iter()
            .find(|function| function.name == "add")
            .expect("Swift/Kotlin add function");
        assert_eq!(
            (
                add.nloc,
                add.cyclomatic_complexity,
                add.token_count,
                add.parameter_count(),
                add.length(),
            ),
            (6, 3, add_tokens, 2, 6)
        );
        assert_eq!(add.long_name, "add a : Int , b : Int");
        let main = file
            .function_list
            .iter()
            .find(|function| function.name == "main")
            .expect("Swift/Kotlin main function");
        assert_eq!(
            (
                main.nloc,
                main.cyclomatic_complexity,
                main.token_count,
                main.parameter_count()
            ),
            (3, 1, 14, 0)
        );
        assert_eq!((main.start_line, main.end_line), (7, 9));
        assert_eq!(main.long_name, "main");
    }

    for (filename, source, complexity) in [
        (
            "optional.swift",
            concat!(
                "func choose(a: Int?, b: Int) -> Int {\n",
                "  return a ?? b\n",
                "}\n",
            ),
            1,
        ),
        (
            "optional.kt",
            concat!(
                "fun choose(a: Int?, b: Int): Int {\n",
                "    return a ?: b\n",
                "}\n",
            ),
            2,
        ),
    ] {
        let file = analyze_source_code(filename, source).expect("optional analysis should succeed");
        assert_eq!(file.function_list.len(), 1);
        let choose = &file.function_list[0];
        assert_eq!(
            (
                choose.nloc,
                choose.cyclomatic_complexity,
                choose.token_count,
                choose.parameter_count(),
                choose.length(),
            ),
            (3, complexity, 19, 2, 3)
        );
        assert_eq!(choose.long_name, "choose a : Int? , b : Int");
    }

    for (filename, source, add_tokens, add_long, main_long, main_line) in [
        (
            "sample.dart",
            concat!(
                "int add(int a, int b) {\n",
                "  if (a > b && b > 0) {\n",
                "    return a;\n",
                "  }\n",
                "  return b;\n",
                "}\n",
                "void main() { add(1, 2); }\n",
            ),
            28,
            "add( int a , int b)",
            "main()",
            7,
        ),
        (
            "sample.php",
            concat!(
                "<?php\n",
                "function add($a, $b) {\n",
                "  if ($a > $b && $b > 0) {\n",
                "    return $a;\n",
                "  }\n",
                "  return $b;\n",
                "}\n",
                "function main() { return add(1, 2); }\n",
                "?>\n",
            ),
            25,
            "add $a $b",
            "main",
            8,
        ),
    ] {
        let file = analyze_source_code(filename, source).expect("Dart/PHP analysis should succeed");
        assert_eq!(file.function_list.len(), 2);
        let add = file
            .function_list
            .iter()
            .find(|function| function.name == "add")
            .expect("Dart/PHP add function");
        assert_eq!(
            (
                add.nloc,
                add.cyclomatic_complexity,
                add.token_count,
                add.parameter_count(),
                add.length(),
            ),
            (6, 3, add_tokens, 2, 6)
        );
        assert_eq!(add.long_name, add_long);
        let main = file
            .function_list
            .iter()
            .find(|function| function.name == "main")
            .expect("Dart/PHP main function");
        assert_eq!(
            (
                main.nloc,
                main.cyclomatic_complexity,
                main.token_count,
                main.parameter_count()
            ),
            (1, 1, 12, 0)
        );
        assert_eq!((main.start_line, main.end_line), (main_line, main_line));
        assert_eq!(main.long_name, main_long);
    }

    let ruby = analyze_source_code(
        "sample.rb",
        concat!(
            "def add(a, b)\n",
            "  if a > b && b\n",
            "    return a\n",
            "  end\n",
            "  return b\n",
            "end\n",
            "\n",
            "def main\n",
            "  return add(1, 2)\n",
            "end\n",
        ),
    )
    .expect("Ruby analysis should succeed");
    assert_eq!(ruby.function_list.len(), 2);
    let add = ruby
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("Ruby add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (6, 3, 18, 2, 6)
    );
    assert_eq!(add.long_name, "add a , b )");
    let main = ruby
        .function_list
        .iter()
        .find(|function| function.name == "main")
        .expect("Ruby main function");
    assert_eq!(
        (
            main.nloc,
            main.cyclomatic_complexity,
            main.token_count,
            main.parameter_count()
        ),
        (3, 1, 9, 0)
    );
    assert_eq!((main.start_line, main.end_line), (8, 10));
    assert_eq!(main.long_name, "main");

    let empty_ruby = analyze_source_code("empty.rb", "def main()\nend\n")
        .expect("empty Ruby method analysis should succeed");
    assert_eq!(empty_ruby.function_list.len(), 1);
    let empty_main = &empty_ruby.function_list[0];
    assert_eq!(
        (
            empty_main.nloc,
            empty_main.token_count,
            empty_main.parameter_count()
        ),
        (2, 4, 0)
    );
    assert_eq!(empty_main.long_name, "main )");

    let modifier_ruby = analyze_source_code(
        "modifier.rb",
        concat!(
            "def choose(a)\n",
            "  return a if a\n",
            "end\n",
            "\n",
            "def main\n",
            "  1\n",
            "end\n",
        ),
    )
    .expect("modifier Ruby analysis should succeed");
    assert_eq!(modifier_ruby.function_list.len(), 2);
    let choose = modifier_ruby
        .function_list
        .iter()
        .find(|function| function.name == "choose")
        .expect("modifier Ruby function");
    assert_eq!(
        (
            choose.nloc,
            choose.cyclomatic_complexity,
            choose.token_count
        ),
        (3, 2, 9)
    );
    assert!(
        modifier_ruby
            .function_list
            .iter()
            .any(|function| function.name == "main")
    );

    let lua = analyze_source_code(
        "sample.lua",
        concat!(
            "function add(a, b)\n",
            "  if a > b and b then\n",
            "    return a\n",
            "  end\n",
            "  return b\n",
            "end\n",
            "\n",
            "function main()\n",
            "  return add(1, 2)\n",
            "end\n",
        ),
    )
    .expect("Lua analysis should succeed");
    assert_eq!(lua.function_list.len(), 2);
    let add = lua
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("Lua add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (6, 3, 19, 2, 6)
    );
    assert_eq!(add.long_name, "add a , b )");
    let main = lua
        .function_list
        .iter()
        .find(|function| function.name == "main")
        .expect("Lua main function");
    assert_eq!(
        (
            main.nloc,
            main.cyclomatic_complexity,
            main.token_count,
            main.parameter_count()
        ),
        (3, 1, 11, 0)
    );
    assert_eq!((main.start_line, main.end_line), (8, 10));
    assert_eq!(main.long_name, "main )");

    let perl = analyze_source_code(
        "sample.pl",
        concat!(
            "sub add {\n",
            "  if (1 && 0) {\n",
            "    return 1;\n",
            "  }\n",
            "  return 0;\n",
            "}\n",
            "sub main {\n",
            "  return add(1, 2);\n",
            "}\n",
        ),
    )
    .expect("Perl analysis should succeed");
    assert_eq!(perl.function_list.len(), 2);
    let add = perl
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("Perl add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (6, 3, 16, 0, 6)
    );
    assert_eq!(add.long_name, "add");
    let main = perl
        .function_list
        .iter()
        .find(|function| function.name == "main")
        .expect("Perl main function");
    assert_eq!(
        (
            main.nloc,
            main.cyclomatic_complexity,
            main.token_count,
            main.parameter_count()
        ),
        (3, 1, 10, 0)
    );
    assert_eq!((main.start_line, main.end_line), (7, 9));
    assert_eq!(main.long_name, "main");

    for (filename, source, add_tokens, main_tokens, add_long, main_long, main_lines, add_lines) in [
        (
            "sample.zig",
            concat!(
                "fn add(a: i32, b: i32) i32 {\n",
                "    if (a > b and b > 0) {\n",
                "        return a;\n",
                "    }\n",
                "    return b;\n",
                "}\n",
                "fn main() void {\n",
                "    _ = add(1, 2);\n",
                "}\n",
            ),
            32,
            16,
            "add a : i32 , b : i32",
            "main",
            (7, 9),
            6,
        ),
        (
            "sample.scala",
            concat!(
                "def add(a: Int, b: Int): Int = {\n",
                "  if (a > b && b > 0) { return a }\n",
                "  return b\n",
                "}\n",
                "def main(): Unit = {\n",
                "  add(1, 2)\n",
                "}\n",
            ),
            32,
            15,
            "add a : Int , b : Int",
            "main",
            (5, 7),
            4,
        ),
    ] {
        let file =
            analyze_source_code(filename, source).expect("Zig/Scala analysis should succeed");
        assert_eq!(file.function_list.len(), 2);
        let add = file
            .function_list
            .iter()
            .find(|function| function.name == "add")
            .expect("Zig/Scala add function");
        assert_eq!(
            (
                add.nloc,
                add.cyclomatic_complexity,
                add.token_count,
                add.parameter_count(),
                add.length(),
            ),
            (add_lines, 3, add_tokens, 2, add_lines)
        );
        assert_eq!(add.long_name, add_long);
        let main = file
            .function_list
            .iter()
            .find(|function| function.name == "main")
            .expect("Zig/Scala main function");
        assert_eq!(main.token_count, main_tokens);
        assert_eq!((main.start_line, main.end_line), main_lines);
        assert_eq!(main.long_name, main_long);
    }

    let groovy = analyze_source_code(
        "sample.groovy",
        concat!(
            "def add(a, b) {\n",
            "  if (a > b && b) { return a }\n",
            "  return b\n",
            "}\n",
            "def main() { return add(1, 2) }\n",
        ),
    )
    .expect("Groovy analysis should succeed");
    assert_eq!(groovy.function_list.len(), 2);
    let add = groovy
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("Groovy add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (4, 3, 21, 2, 4)
    );
    assert_eq!(add.long_name, "add a , b");
    let main = groovy
        .function_list
        .iter()
        .find(|function| function.name == "main")
        .expect("Groovy main function");
    assert_eq!(
        (
            main.nloc,
            main.cyclomatic_complexity,
            main.token_count,
            main.parameter_count()
        ),
        (1, 1, 11, 0)
    );
    assert_eq!((main.start_line, main.end_line), (5, 5));
    assert_eq!(main.long_name, "main");

    for (filename, source, add_expected, add_long, main_expected, main_long, main_lines) in [
        (
            "sample.sol",
            concat!(
                "contract Math {\n",
                "  function add(uint a, uint b) public pure returns (uint) {\n",
                "    if (a > b && b > 0) { return a; }\n",
                "    return b;\n",
                "  }\n",
                "  function main() public pure returns (uint) { return add(1, 2); }\n",
                "}\n",
            ),
            (4, 3, 35, 2, 4),
            "add uint a , uint b",
            (1, 1, 20, 0),
            "main",
            (6, 6),
        ),
        (
            "sample.gd",
            concat!(
                "func add(a, b):\n",
                "    if a > b and b:\n",
                "        return a\n",
                "    return b\n",
                "\n",
                "func main():\n",
                "    return add(1, 2)\n",
            ),
            (4, 3, 18, 2, 4),
            "add( a , b )",
            (2, 1, 11, 0),
            "main( )",
            (6, 7),
        ),
    ] {
        let file = analyze_source_code(filename, source)
            .expect("Solidity/GDScript analysis should succeed");
        assert_eq!(file.function_list.len(), 2);
        let add = file
            .function_list
            .iter()
            .find(|function| function.name == "add")
            .expect("Solidity/GDScript add function");
        assert_eq!(
            (
                add.nloc,
                add.cyclomatic_complexity,
                add.token_count,
                add.parameter_count(),
                add.length(),
            ),
            add_expected
        );
        assert_eq!(add.long_name, add_long);
        let main = file
            .function_list
            .iter()
            .find(|function| function.name == "main")
            .expect("Solidity/GDScript main function");
        assert_eq!(
            (
                main.nloc,
                main.cyclomatic_complexity,
                main.token_count,
                main.parameter_count(),
            ),
            main_expected
        );
        assert_eq!((main.start_line, main.end_line), main_lines);
        assert_eq!(main.long_name, main_long);
    }

    let ttcn = analyze_source_code(
        "sample.ttcn",
        concat!(
            "function add(integer a, integer b) {\n",
            "  if (a > b and b) {\n",
            "    return a;\n",
            "  }\n",
            "  return b;\n",
            "}\n",
        ),
    )
    .expect("TTCN analysis should succeed");
    assert_eq!(ttcn.function_list.len(), 1);
    let add = &ttcn.function_list[0];
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (6, 3, 27, 2, 6)
    );
    assert_eq!(add.long_name, "add( integer a , integer b)");

    let objc = analyze_source_code(
        "sample.m",
        concat!(
            "int add(int a, int b) {\n",
            "  if (a > b && b) { return a; }\n",
            "  return b;\n",
            "}\n",
            "\n",
            "@implementation Math\n",
            "- (int)add:(int)a b:(int)b {\n",
            "  if (a > b && b) { return a; }\n",
            "  return b;\n",
            "}\n",
            "@end\n",
        ),
    )
    .expect("Objective-C analysis should succeed");
    assert_eq!(objc.function_list.len(), 2);
    let c_add = objc
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("Objective-C C function");
    assert_eq!(
        (
            c_add.nloc,
            c_add.cyclomatic_complexity,
            c_add.token_count,
            c_add.parameter_count(),
            c_add.length(),
        ),
        (4, 3, 26, 2, 4)
    );
    assert_eq!(c_add.long_name, "add( int a , int b)");
    let method = objc
        .function_list
        .iter()
        .find(|function| function.name == "add: b:")
        .expect("Objective-C selector method");
    assert_eq!(
        (
            method.nloc,
            method.cyclomatic_complexity,
            method.token_count,
            method.parameter_count(),
            method.length(),
        ),
        (4, 3, 30, 0, 4)
    );
    assert_eq!(method.long_name, "add:( int ) b:( int )");
    assert_eq!((method.start_line, method.end_line), (7, 10));

    for (filename, source, main_tokens) in [
        ("literal.erl", "add(A, B) -> 1.\nmain() -> 2.\n", 7),
        (
            "sample.erl",
            "add(A, B) -> A + B.\nmain() -> add(1, 2).\n",
            6,
        ),
    ] {
        let file = analyze_source_code(filename, source).expect("Erlang analysis should succeed");
        assert_eq!(file.function_list.len(), 2);
        let add = file
            .function_list
            .iter()
            .find(|function| function.name == "add")
            .expect("Erlang add function");
        assert_eq!(
            (
                add.nloc,
                add.cyclomatic_complexity,
                add.token_count,
                add.parameter_count(),
                add.length(),
            ),
            (1, 1, 10, 2, 1)
        );
        assert_eq!(add.long_name, "add( A , B )");
        let main = file
            .function_list
            .iter()
            .find(|function| function.name == "main")
            .expect("Erlang main function");
        assert_eq!(
            (
                main.nloc,
                main.cyclomatic_complexity,
                main.token_count,
                main.parameter_count()
            ),
            (1, 1, main_tokens, 0)
        );
        assert_eq!(main.long_name, "main( )");
    }

    let fortran = analyze_source_code(
        "sample.f90",
        concat!(
            "function add(a, b)\n",
            "  if (a > b .and. b > 0) then\n",
            "    return a\n",
            "  end if\n",
            "  return b\n",
            "end function add\n",
            "function main()\n",
            "  return 1\n",
            "end function main\n",
        ),
    )
    .expect("Fortran analysis should succeed");
    assert_eq!(fortran.function_list.len(), 2);
    let add = fortran
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("Fortran add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (6, 3, 23, 2, 6)
    );
    assert_eq!(add.long_name, "add( a , b )");
    let main = fortran
        .function_list
        .iter()
        .find(|function| function.name == "main")
        .expect("Fortran main function");
    assert_eq!(
        (
            main.nloc,
            main.cyclomatic_complexity,
            main.token_count,
            main.parameter_count()
        ),
        (3, 1, 6, 0)
    );
    assert_eq!((main.start_line, main.end_line), (7, 9));
    assert_eq!(main.long_name, "main( )");

    let st = analyze_source_code(
        "sample.st",
        concat!(
            "FUNCTION Add\n",
            "  IF 1 > 0 AND 1 THEN\n",
            "    1;\n",
            "  END_IF\n",
            "END_FUNCTION\n",
            "FUNCTION Main\n",
            "  1;\n",
            "END_FUNCTION\n",
        ),
    )
    .expect("Structured Text analysis should succeed");
    assert_eq!(st.function_list.len(), 2);
    let add = st
        .function_list
        .iter()
        .find(|function| function.name == "Add")
        .expect("Structured Text Add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (5, 3, 12, 0, 5)
    );
    assert_eq!(add.long_name, "Add");
    let main = st
        .function_list
        .iter()
        .find(|function| function.name == "Main")
        .expect("Structured Text Main function");
    assert_eq!(
        (
            main.nloc,
            main.cyclomatic_complexity,
            main.token_count,
            main.parameter_count()
        ),
        (3, 1, 4, 0)
    );
    assert_eq!((main.start_line, main.end_line), (6, 8));
    assert_eq!(main.long_name, "Main");

    let r = analyze_source_code(
        "sample.r",
        concat!(
            "add <- function(a, b) {\n",
            "  if (a > b && b) {\n",
            "    return(a)\n",
            "  }\n",
            "  return(b)\n",
            "}\n",
            "main <- function() {\n",
            "  return(add(1, 2))\n",
            "}\n",
        ),
    )
    .expect("R analysis should succeed");
    assert_eq!(r.function_list.len(), 2);
    let add = r
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("R add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (7, 3, 39, 2, 7)
    );
    assert_eq!(add.long_name, "add( a , b)");
    let main = r
        .function_list
        .iter()
        .find(|function| function.name == "main")
        .expect("R main function");
    assert_eq!(
        (
            main.nloc,
            main.cyclomatic_complexity,
            main.token_count,
            main.parameter_count()
        ),
        (3, 1, 17, 0)
    );
    assert_eq!((main.start_line, main.end_line), (7, 9));
    assert_eq!(main.long_name, "main()");

    let plsql = analyze_source_code(
        "sample.sql",
        concat!(
            "CREATE OR REPLACE PROCEDURE process_order(\n",
            "  p_order_id IN NUMBER,\n",
            "  p_status OUT VARCHAR2\n",
            ") IS\n",
            "BEGIN\n",
            "  IF p_order_id > 0 AND p_status IS NOT NULL THEN\n",
            "    NULL;\n",
            "  END IF;\n",
            "  NULL;\n",
            "END process_order;\n",
        ),
    )
    .expect("PL/SQL analysis should succeed");
    assert_eq!(plsql.function_list.len(), 1);
    let procedure = &plsql.function_list[0];
    assert_eq!(
        (
            procedure.nloc,
            procedure.cyclomatic_complexity,
            procedure.token_count,
            procedure.parameter_count(),
            procedure.length(),
        ),
        (10, 3, 49, 2, 10)
    );
    assert_eq!(procedure.name, "process_order");
    assert_eq!(
        procedure.long_name,
        "process_order(p_order_id IN NUMBER, p_status OUT VARCHAR2)"
    );
    assert_eq!((procedure.start_line, procedure.end_line), (1, 10));

    let cobol = analyze_source_code(
        "sample.cbl",
        concat!(
            "000100 IDENTIFICATION DIVISION.\n",
            "000200 PROGRAM-ID. HELLO.\n",
            "000300 PROCEDURE DIVISION.\n",
            "000400 MAIN.\n",
            "000500     MOVE \"HI\" TO WS-MSG.\n",
            "000600     GOBACK.\n",
        ),
    )
    .expect("COBOL analysis should succeed");
    assert_eq!(cobol.function_list.len(), 1);
    let main = &cobol.function_list[0];
    assert_eq!(
        (
            main.nloc,
            main.cyclomatic_complexity,
            main.token_count,
            main.parameter_count(),
            main.length(),
        ),
        (3, 1, 8, 0, 3)
    );
    assert_eq!(main.name, "MAIN");
    assert_eq!(main.long_name, "MAIN");
    assert_eq!((main.start_line, main.end_line), (4, 6));

    for (filename, source, main_parameters) in [
        (
            "sample.ml",
            "let add a b = a + b\nlet main () = add 1 2\n",
            1,
        ),
        (
            "sample.fs",
            "let add a b = a + b\nlet main () = add 1 2\n",
            0,
        ),
    ] {
        let file = analyze_source_code(filename, source).expect("OCaml/F# analysis should succeed");
        assert_eq!(file.function_list.len(), 2);
        let add = file
            .function_list
            .iter()
            .find(|function| function.name == "add")
            .expect("OCaml/F# add function");
        assert_eq!(
            (
                add.nloc,
                add.cyclomatic_complexity,
                add.token_count,
                add.parameter_count(),
                add.length(),
            ),
            (1, 1, 8, 2, 1)
        );
        assert_eq!(add.long_name, "add a , b");
        let main = file
            .function_list
            .iter()
            .find(|function| function.name == "main")
            .expect("OCaml/F# main function");
        assert_eq!(
            (
                main.nloc,
                main.cyclomatic_complexity,
                main.token_count,
                main.parameter_count()
            ),
            (1, 1, 7, main_parameters)
        );
        assert_eq!(main.long_name, "main ()");
        assert_eq!((main.start_line, main.end_line), (2, 2));
    }

    let gherkin = analyze_source_code(
        "sample.feature",
        "Feature: demo\n  Scenario: add\n    Given a\n    When b\n    Then c\n",
    )
    .expect("Gherkin analysis should succeed");
    assert_eq!(gherkin.function_list.len(), 1);
    let scenario = &gherkin.function_list[0];
    assert_eq!(
        (
            scenario.nloc,
            scenario.cyclomatic_complexity,
            scenario.token_count,
            scenario.parameter_count(),
            scenario.length(),
        ),
        (4, 1, 4, 0, 4)
    );
    assert_eq!(scenario.name, "Scenario: add");
    assert_eq!(scenario.long_name, "Scenario: add");
    assert_eq!((scenario.start_line, scenario.end_line), (2, 5));

    for (filename, source, name, expected, long_name) in [
        (
            "macro.twig",
            "{% macro add(a, b) %}\n  {{ a + b }}\n{% endmacro %}\n",
            "add",
            (3, 1, 15, 2, 3),
            "add a , b",
        ),
        (
            "block.twig",
            "{% block content %}\n  Hello\n{% endblock %}\n",
            "content",
            (3, 1, 6, 0, 3),
            "content",
        ),
    ] {
        let file = analyze_source_code(filename, source).expect("Twig analysis should succeed");
        assert_eq!(file.function_list.len(), 1);
        let function = &file.function_list[0];
        assert_eq!(function.name, name);
        assert_eq!(
            (
                function.nloc,
                function.cyclomatic_complexity,
                function.token_count,
                function.parameter_count(),
                function.length(),
            ),
            expected
        );
        assert_eq!(function.long_name, long_name);
        assert_eq!((function.start_line, function.end_line), (1, 3));
    }

    let vue = analyze_source_code(
        "sample.vue",
        "<script>\nfunction add(a, b) {\n  return a + b;\n}\n</script>\n",
    )
    .expect("Vue analysis should succeed");
    assert_eq!(vue.function_list.len(), 1);
    let add = &vue.function_list[0];
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (3, 1, 12, 2, 3)
    );
    assert_eq!(add.name, "add");
    assert_eq!(add.long_name, "add ( a , b )");
    assert_eq!((add.start_line, add.end_line), (2, 4));

    let svelte = analyze_source_code(
        "sample.svelte",
        "<script>\nfunction add(a, b) {\n  return a + b;\n}\n</script>\n",
    )
    .expect("Svelte analysis should succeed");
    assert_eq!(svelte.function_list.len(), 2);
    let add = svelte
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("Svelte add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count()
        ),
        (3, 1, 12, 2)
    );
    assert_eq!((add.start_line, add.end_line), (2, 4));
    let component = svelte
        .function_list
        .iter()
        .find(|function| function.name == "(component)")
        .expect("Svelte component function");
    assert_eq!(
        (
            component.nloc,
            component.cyclomatic_complexity,
            component.token_count,
            component.parameter_count(),
            component.length(),
        ),
        (1, 1, 3, 0, 3)
    );
    assert_eq!(component.long_name, "(component)");
    assert_eq!((component.start_line, component.end_line), (2, 4));

    let c_like_source = concat!(
        "class Greeter {\n",
        "  int add(int a, int b) {\n",
        "    if (a > b && b != 0) {\n",
        "      return a;\n",
        "    }\n",
        "    return b;\n",
        "  }\n",
        "  void main() { add(1, 2); }\n",
        "}\n",
    );
    for filename in ["sample.java", "sample.cs"] {
        let file =
            analyze_source_code(filename, c_like_source).expect("C-like analysis should succeed");
        let add = file
            .function_list
            .iter()
            .find(|function| function.name == "Greeter::add")
            .expect("C-like add method");
        assert_eq!(
            (
                add.nloc,
                add.cyclomatic_complexity,
                add.token_count,
                add.parameter_count(),
                add.length(),
            ),
            (6, 3, 28, 2, 6)
        );
        assert_eq!(add.long_name, "Greeter::add( int a , int b)");
        let main = file
            .function_list
            .iter()
            .find(|function| function.name == "Greeter::main")
            .expect("C-like main method");
        assert_eq!((main.nloc, main.token_count, main.start_line), (1, 12, 8));
        assert_eq!(main.long_name, "Greeter::main()");
    }

    let go = analyze_source_code(
        "sample.go",
        concat!(
            "package main\n",
            "\n",
            "func add(a int, b int) int {\n",
            "\tif a > b && b != 0 {\n",
            "\t\treturn a\n",
            "\t}\n",
            "\treturn b\n",
            "}\n",
            "\n",
            "func main() { add(1, 2) }\n",
        ),
    )
    .expect("Go analysis should succeed");
    let add = go
        .function_list
        .iter()
        .find(|function| function.name == "add")
        .expect("Go add function");
    assert_eq!(
        (
            add.nloc,
            add.cyclomatic_complexity,
            add.token_count,
            add.parameter_count(),
            add.length(),
        ),
        (6, 3, 26, 2, 6)
    );
    assert_eq!(add.long_name, "add a int , b int");
    let main = go
        .function_list
        .iter()
        .find(|function| function.name == "main")
        .expect("Go main function");
    assert_eq!((main.nloc, main.token_count, main.start_line), (1, 12, 10));
    assert_eq!(main.long_name, "main");

    let modified = EngineBuilder::new()
        .extension_name("modified")
        .build()
        .expect("modified engine should build")
        .analyze_source(
            "extensions.c",
            concat!(
                "int choose(int x) {\n",
                "  switch (x) {\n",
                "    case 1:\n",
                "      return 1;\n",
                "    case 2:\n",
                "      return 2;\n",
                "    default:\n",
                "      return 0;\n",
                "  }\n",
                "}\n",
                "int global = choose(1);\n",
            ),
        )
        .expect("modified analysis should succeed");
    let choose = modified
        .function_list
        .iter()
        .find(|function| function.name == "choose")
        .expect("modified choose function");
    assert_eq!(choose.cyclomatic_complexity, 2);

    let duplicate_function = concat!(
        " void func6(int param) {\n",
        "                int result, i = 0;\n",
        "                for (; i < 10; i++) {\n",
        "                     print(\"abc\");result += i + i;\n",
        "                }\n",
        "            }\n",
        "        ",
    );
    let duplicate_source = duplicate_function.repeat(4);
    let dup_engine = EngineBuilder::new()
        .extension_name("duplicate")
        .build()
        .expect("duplicate engine should build");
    let duplicate_file = dup_engine
        .analyze_source("f3.cpp", &duplicate_source)
        .expect("duplicate analysis should succeed");
    let duplicate_report = detect_duplicates(std::slice::from_ref(&duplicate_file));
    assert_eq!(duplicate_report.blocks.len(), 1);
    assert_eq!(duplicate_report.blocks[0].len(), 4);
    let duplicate_lines: Vec<(i64, i64)> = duplicate_report.blocks[0]
        .iter()
        .map(|snippet| (snippet.start_line, snippet.end_line))
        .collect();
    assert_eq!(duplicate_lines, vec![(1, 6), (7, 12), (13, 18), (19, 24)]);
    assert_eq!(
        format!("{:.2}%", duplicate_report.duplicate_rate * 100.0),
        "98.67%"
    );
    assert_eq!(
        format!("{:.2}%", duplicate_report.unique_rate * 100.0),
        "31.40%"
    );
    let threshold_file = dup_engine
        .analyze_source("f3.cpp", &duplicate_function.repeat(3))
        .expect("threshold duplicate analysis should succeed");
    let threshold_report = detect_duplicates_with_threshold(&[threshold_file], 50);
    assert_eq!(threshold_report.blocks.len(), 1);
    assert_eq!(threshold_report.blocks[0].len(), 3);
    assert_eq!(
        (
            threshold_report.blocks[0][0].start_line,
            threshold_report.blocks[0][0].end_line
        ),
        (1, 6)
    );

    let options = ReportOptions {
        generated_at: "2026-12-19 21:13".to_owned(),
        thresholds: BTreeMap::from([
            ("cyclomatic_complexity".to_owned(), 2),
            ("nloc".to_owned(), 1_000_000),
            ("parameter_count".to_owned(), 100),
        ]),
        ..Default::default()
    };
    let report = lizardrs::output::html::render(&[c, rust], &options);
    assert!(report.contains("Code Complexity Report"));
    assert!(report.contains("greater-value"));
    assert!(report.contains("2026-12-19 21:13"));

    let root = std::env::temp_dir().join(format!("lizardrs-compat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("nested")).expect("create discovery fixture");
    std::fs::write(root.join(".gitignore"), "skip.c\n").expect("write ignore file");
    std::fs::write(root.join("a.c"), "int a() { return 1; }\n").expect("write C fixture");
    std::fs::write(root.join("duplicate.c"), "int a() { return 1; }\n")
        .expect("write duplicate fixture");
    std::fs::write(root.join("skip.c"), "int skipped() { return 0; }\n")
        .expect("write ignored fixture");
    std::fs::write(root.join("nested/b.rs"), "fn b() -> i32 { 1 }\n").expect("write Rust fixture");
    let root_arg = root.to_string_lossy().into_owned();
    let discovered = get_all_source_files(std::slice::from_ref(&root_arg), &[], &[], true);
    assert_eq!(
        discovered,
        vec![
            root.join("a.c").to_string_lossy().into_owned(),
            root.join("nested/b.rs").to_string_lossy().into_owned(),
        ]
    );
    let without_ignore = get_all_source_files(&[root_arg], &[], &[], false);
    assert!(without_ignore.iter().any(|path| path.ends_with("skip.c")));
    std::fs::remove_dir_all(root).expect("remove discovery fixture");

    let cpp = analyze_source_code("a.cpp", "struct A { void foo() const && {} };\n")
        .expect("C++ ref-qualifier analysis should succeed");
    assert_eq!(cpp.function_list.len(), 1);
    assert_eq!(cpp.function_list[0].long_name, "A::foo() const &&");
    assert_eq!(cpp.function_list[0].cyclomatic_complexity, 1);

    let objc = analyze_source_code(
        "check.mm",
        "template<class T> bool check() { return true && requires(T value) { value.valid(); }; }\n",
    )
    .expect("Objective-C++ requires analysis should succeed");
    assert_eq!(objc.function_list.len(), 1);
    assert_eq!(objc.function_list[0].name, "check");

    let twig = analyze_source_code("page.twig", "{% include 'row.twig' %}\n")
        .expect("Twig template analysis should succeed");
    assert_eq!(twig.function_list.len(), 1);
    assert_eq!(twig.function_list[0].name, "(template)");

    let twig_block =
        analyze_source_code("page.twig", "{% block b %}{{ a ? b : c }}{% endblock %}\n")
            .expect("Twig block analysis should succeed");
    assert_eq!(twig_block.function_list.len(), 1);
    assert_eq!(twig_block.function_list[0].name, "b");
    assert_eq!(twig_block.function_list[0].cyclomatic_complexity, 2);
    assert!(twig_block.function_list[0].defined_in_function);

    // Verify deterministic parallel analysis matches serial analysis exactly.
    let req = ScanRequest::paths(["src/domain/lang"]).use_gitignore(false);
    let serial = EngineBuilder::new()
        .threads(1)
        .build()
        .expect("serial engine")
        .scan(&req)
        .expect("serial scan")
        .files;
    let parallel = EngineBuilder::new()
        .threads(8)
        .build()
        .expect("parallel engine")
        .scan(&req)
        .expect("parallel scan")
        .files;
    assert_eq!(serial.len(), parallel.len());
    assert!(!serial.is_empty());
    let serial_csv = lizardrs::output::structured::csv(&serial, true);
    let parallel_csv = lizardrs::output::structured::csv(&parallel, true);
    assert_eq!(serial_csv, parallel_csv);

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let cycle_root =
            std::env::temp_dir().join(format!("lizardrs-cycle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cycle_root);
        let sub = cycle_root.join("sub");
        std::fs::create_dir_all(&sub).expect("create symlink cycle dir");
        std::fs::write(sub.join("ok.c"), "int ok(void) { return 1; }\n").expect("write ok.c");
        symlink(&cycle_root, sub.join("loop")).expect("create directory cycle symlink");
        let found = get_all_source_files(
            &[cycle_root.to_string_lossy().into_owned()],
            &[],
            &[],
            false,
        );
        assert_eq!(found.len(), 1);
        assert!(found[0].ends_with("ok.c"));
        std::fs::remove_dir_all(&cycle_root).expect("remove symlink cycle dir");
    }

    println!("compat tests passed");
}
