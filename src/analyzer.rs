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
    context.extensions = extensions.to_vec();
    context.record_tokens = extensions.iter().any(|extension| extension.needs_tokens());
    for extension in extensions {
        extension.start_file(&mut context);
    }
    let tokens = (reader.tokenize)(code);
    (reader.analyze)(filename, tokens, &mut context)?;
    let mut file = context.finish();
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
    let mut result: Vec<FileInformation> = files
        .iter()
        .map(|filename| analyze_one(filename, extensions))
        .collect();
    for extension in extensions {
        extension.cross_file(&mut result);
    }
    result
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
