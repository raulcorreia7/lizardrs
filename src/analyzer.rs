use crate::analysis::AnalysisContext;
use crate::discovery::{get_all_source_files, read_source};
use crate::model::FileInformation;
use crate::reader::{fallback_reader, reader_for_filename};
use std::path::Path;

pub fn analyze_source_code(filename: &str, code: &str) -> Result<FileInformation, String> {
    let reader = reader_for_filename(filename).unwrap_or_else(fallback_reader);
    let mut context = AnalysisContext::new(
        filename,
        reader.language_names,
        reader.conditions,
    );
    let tokens = (reader.tokenize)(code);
    (reader.analyze)(filename, tokens, &mut context)?;
    Ok(context.finish())
}

pub fn analyze_paths(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
) -> Vec<FileInformation> {
    let files = get_all_source_files(paths, exclude_patterns, languages, use_gitignore);
    analyze_files(files)
}

pub fn analyze_files(files: Vec<String>) -> Vec<FileInformation> {
    files.iter().map(|filename| analyze_one(filename)).collect()
}

fn analyze_one(filename: &str) -> FileInformation {
    let code = match read_source(Path::new(filename)) {
        Ok(code) => code,
        Err(_) => {
            eprintln!("Error: Fail to read source file '{filename}'");
            return FileInformation::new(filename, 0);
        }
    };
    match analyze_source_code(filename, &code) {
        Ok(file) => file,
        Err(error) => {
            eprintln!("Error: Fail to parse file '{filename}': {error}");
            FileInformation::new(filename, 0)
        }
    }
}
