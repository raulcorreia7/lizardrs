use lizardrs::output::{OutputScheme, structured};
use lizardrs::{EngineBuilder, Extension, FileInfo, FunctionInfo, MetricValue, get_extensions};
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

const SOURCE: &str = concat!(
    "int add(int a, int b, int c, int d, int e) {\n",
    "  bool flag = a;\n",
    "  if (a && b) { return a; }\n",
    "  return b;\n",
    "}\n",
    "int other(int a, int b, int c, int d, int e) {\n",
    "  goto done;\n",
    "  done: return 1;\n",
    "}\n",
);

fn load(name: &str) -> Vec<Arc<dyn Extension>> {
    get_extensions(&[name.to_owned()]).expect("load extension")
}

fn function<'a>(file: &'a FileInfo, name: &str) -> &'a FunctionInfo {
    file.function_list
        .iter()
        .find(|function| function.name == name)
        .expect("fixture function")
}

fn metric(function: &FunctionInfo, name: &str) -> String {
    function.metric(name).expect("extension metric").to_string()
}

fn main() {
    let file = analyze_source_code_with_extensions("sample.c", SOURCE, &load("exitcount"))
        .expect("exitcount analysis");
    assert_eq!(metric(function(&file, "add"), "exit_count"), "2");
    assert_eq!(metric(function(&file, "other"), "exit_count"), "1");

    let file = analyze_source_code_with_extensions("sample.c", SOURCE, &load("gotocount"))
        .expect("gotocount analysis");
    assert_eq!(metric(function(&file, "add"), "goto_count"), "0");
    assert_eq!(metric(function(&file, "other"), "goto_count"), "1");

    let file = analyze_source_code_with_extensions("sample.c", SOURCE, &load("statementcount"))
        .expect("statementcount analysis");
    assert_eq!(metric(function(&file, "add"), "statement_count"), "5");
    assert_eq!(metric(function(&file, "other"), "statement_count"), "3");

    let file = analyze_source_code_with_extensions("sample.c", SOURCE, &load("boolcount"))
        .expect("boolcount analysis");
    assert_eq!(file.extra.get("bool_count"), Some(&MetricValue::Integer(1)));

    let file = analyze_source_code_with_extensions("sample.c", SOURCE, &load("nonstrict"))
        .expect("nonstrict analysis");
    assert_eq!(function(&file, "add").cyclomatic_complexity, 2);

    let extensions = load("duplicated_param_list");
    let mut files = vec![
        analyze_source_code_with_extensions("a.c", SOURCE, &extensions).expect("first file"),
        analyze_source_code_with_extensions("b.c", SOURCE, &extensions).expect("second file"),
    ];
    extensions[0].cross_file(&mut files);
    assert_eq!(
        metric(function(&files[0], "add"), "parameter_list_duplicates"),
        "4"
    );
    assert_eq!(
        metric(
            function(&files[0], "add"),
            "parameter_list_duplicated_in_files"
        ),
        "2"
    );

    let mut final_files = files.clone();
    let (rows, _) = extensions[0].cross_file_rows(&mut final_files);
    let rows = rows.expect("duplicated_param_list separates text rows");
    assert_eq!(
        metric(function(&rows[0], "add"), "parameter_list_duplicates"),
        "0"
    );
    assert_eq!(
        metric(
            function(&final_files[0], "add"),
            "parameter_list_duplicates"
        ),
        "4"
    );

    let scheme = OutputScheme::for_extensions(&load("exitcount"));
    let csv = structured::csv_with_scheme(&[file], true, &scheme);
    assert!(csv.starts_with(
        "NLOC,CCN,token,PARAM,length,location,file,function,long_name,start,end,exits\n"
    ));
    println!("extension tests passed");
}
