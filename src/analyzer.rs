use crate::analysis::AnalysisContext;
use crate::discovery::{get_all_source_files, read_source};
use crate::extension::Extension;
use crate::model::FileInformation;
use crate::reader::{fallback_reader, reader_for_filename};
use std::path::Path;
use std::sync::Arc;

pub fn analyze_source_code(filename: &str, code: &str) -> Result<FileInformation, String> {
    analyze_source_code_with_extensions(filename, code, &[])
}

pub fn analyze_source_code_with_extensions(
    filename: &str,
    code: &str,
    extensions: &[Arc<dyn Extension>],
) -> Result<FileInformation, String> {
    let reader = reader_for_filename(filename).unwrap_or_else(fallback_reader);
    let mut context = AnalysisContext::new(
        filename,
        reader.language_names,
        reader.conditions,
    );
    context.conditions_case_insensitive = reader.conditions_case_insensitive;
    context.extensions = extensions.to_vec();
    context.record_tokens = extensions.iter().any(|extension| extension.needs_tokens());
    for extension in extensions {
        extension.start_file(&mut context);
    }
    let mut tokens = reader.tokenize_source(filename, code);
    for extension in extensions {
        tokens = extension.preprocess_tokens(tokens, &mut context);
    }
    (reader.analyze)(filename, tokens, &mut context)?;
    for extension in extensions {
        extension.end_file(&mut context);
    }
    let mut file = context.finish();
    apply_extension_defaults(&mut file, extensions);
    for extension in extensions {
        extension.process_file(&mut file);
    }
    Ok(file)
}

pub fn analyze_paths(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
) -> Vec<FileInformation> {
    analyze_paths_with_extensions(paths, exclude_patterns, languages, use_gitignore, &[])
}

pub fn analyze_paths_with_extensions(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
    extensions: &[Arc<dyn Extension>],
) -> Vec<FileInformation> {
    let files = get_all_source_files(paths, exclude_patterns, languages, use_gitignore);
    analyze_files_with_extensions(files, extensions)
}

pub fn analyze_paths_with_extensions_text(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
    extensions: &[Arc<dyn Extension>],
) -> (Vec<FileInformation>, Vec<FileInformation>) {
    let files = get_all_source_files(paths, exclude_patterns, languages, use_gitignore);
    analyze_files_with_extensions_text(files, extensions)
}

pub fn analyze_files(files: Vec<String>) -> Vec<FileInformation> {
    analyze_files_with_extensions(files, &[])
}

pub fn analyze_files_with_extensions(
    files: Vec<String>,
    extensions: &[Arc<dyn Extension>],
) -> Vec<FileInformation> {
    analyze_files_with_extensions_ref(&files, extensions)
}

pub(crate) fn analyze_files_with_extensions_ref(
    files: &[String],
    extensions: &[Arc<dyn Extension>],
) -> Vec<FileInformation> {
    let mut result = analyze_files_per_file(files, extensions);
    for extension in extensions {
        extension.cross_file(&mut result);
    }
    result
}

pub fn analyze_files_with_extensions_text(
    files: Vec<String>,
    extensions: &[Arc<dyn Extension>],
) -> (Vec<FileInformation>, Vec<FileInformation>) {
    let mut result = analyze_files_per_file(&files, extensions);
    let mut rows = result.clone();
    for extension in extensions {
        rows = extension.cross_file_rows(&mut result);
    }
    (result, rows)
}

fn analyze_files_per_file(
    files: &[String],
    extensions: &[Arc<dyn Extension>],
) -> Vec<FileInformation> {
    files
        .iter()
        .map(|filename| analyze_one(filename, extensions))
        .collect()
}

fn apply_extension_defaults(file: &mut FileInformation, extensions: &[Arc<dyn Extension>]) {
    for extension in extensions {
        for column in extension.columns() {
            let Some(default) = column.default else {
                continue;
            };
            for function in &mut file.function_list {
                if function.metric(&column.name).is_none() {
                    function.set_metric(&column.name, default.clone());
                }
            }
        }
    }
}

fn analyze_one(filename: &str, extensions: &[Arc<dyn Extension>]) -> FileInformation {
    let code = match read_source(Path::new(filename)) {
        Ok(code) => code,
        Err(_) => {
            eprintln!("Error: Fail to read source file '{filename}'");
            return FileInformation::new(filename, 0);
        }
    };
    match analyze_source_code_with_extensions(filename, &code, extensions) {
        Ok(file) => file,
        Err(error) => {
            eprintln!("Error: Fail to parse file '{filename}': {error}");
            FileInformation::new(filename, 0)
        }
    }
}
