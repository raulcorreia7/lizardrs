use lizardrs::analyzer::analyze_source_code;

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
    println!("compat tests passed");
}
