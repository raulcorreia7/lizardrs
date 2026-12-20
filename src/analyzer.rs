use crate::analysis::AnalysisContext;
use crate::discovery::{discover_source_files, read_source, DiscoveredFile};
use crate::executor;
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
    analyze_paths_with_extensions_threads(
        paths,
        exclude_patterns,
        languages,
        use_gitignore,
        extensions,
        1,
    )
}

pub fn analyze_paths_with_extensions_threads(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
    extensions: &[Arc<dyn Extension>],
    threads: usize,
) -> Vec<FileInformation> {
    let files = discover_source_files(paths, exclude_patterns, languages, use_gitignore);
    let mut result = analyze_discovered_per_file(&files, extensions, threads);
    for extension in extensions {
        extension.cross_file(&mut result);
    }
    result
}

pub fn analyze_paths_with_extensions_text(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
    extensions: &[Arc<dyn Extension>],
) -> (Vec<FileInformation>, Vec<FileInformation>) {
    analyze_paths_with_extensions_text_threads(
        paths,
        exclude_patterns,
        languages,
        use_gitignore,
        extensions,
        1,
    )
}

pub fn analyze_paths_with_extensions_text_threads(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
    extensions: &[Arc<dyn Extension>],
    threads: usize,
) -> (Vec<FileInformation>, Vec<FileInformation>) {
    let files = discover_source_files(paths, exclude_patterns, languages, use_gitignore);
    let mut result = analyze_discovered_per_file(&files, extensions, threads);
    let mut rows = result.clone();
    for extension in extensions {
        rows = extension.cross_file_rows(&mut result);
    }
    (result, rows)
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

pub fn analyze_files_with_extensions_threads(
    files: &[String],
    extensions: &[Arc<dyn Extension>],
    threads: usize,
) -> Vec<FileInformation> {
    let mut result = analyze_files_per_file(files, extensions, threads);
    for extension in extensions {
        extension.cross_file(&mut result);
    }
    result
}

pub(crate) fn analyze_files_with_extensions_ref(
    files: &[String],
    extensions: &[Arc<dyn Extension>],
) -> Vec<FileInformation> {
    analyze_files_with_extensions_threads(files, extensions, 1)
}

pub fn analyze_files_with_extensions_text(
    files: Vec<String>,
    extensions: &[Arc<dyn Extension>],
) -> (Vec<FileInformation>, Vec<FileInformation>) {
    let mut result = analyze_files_per_file(&files, extensions, 1);
    let mut rows = result.clone();
    for extension in extensions {
        rows = extension.cross_file_rows(&mut result);
    }
    (result, rows)
}

fn write_stderr_line(line: &str) {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn write(fd: i32, buf: *const u8, count: usize) -> isize;
        }
        let mut msg = String::with_capacity(line.len() + 1);
        msg.push_str(line);
        msg.push('\n');
        let bytes = msg.as_bytes();
        // SAFETY: `bytes` points to valid memory of length `bytes.len()`.
        let _ = unsafe { write(2, bytes.as_ptr(), bytes.len()) };
    }
    #[cfg(not(unix))]
    {
        eprintln!("{line}");
    }
}

fn collect_ordered_results(items: Vec<(FileInformation, Option<String>)>) -> Vec<FileInformation> {
    let mut files = Vec::with_capacity(items.len());
    for (file, error) in items {
        if let Some(message) = error {
            write_stderr_line(&message);
        }
        files.push(file);
    }
    files
}

fn analyze_discovered_per_file(
    files: &[DiscoveredFile],
    extensions: &[Arc<dyn Extension>],
    threads: usize,
) -> Vec<FileInformation> {
    let items = executor::execute_indexed(files.len(), threads, |index| {
        let file = &files[index];
        match file.source.as_deref() {
            Some(code) => analyze_loaded(&file.path, code, extensions),
            None => analyze_one(&file.path, extensions),
        }
    });
    collect_ordered_results(items)
}

fn analyze_files_per_file(
    files: &[String],
    extensions: &[Arc<dyn Extension>],
    threads: usize,
) -> Vec<FileInformation> {
    let items = executor::execute_indexed(files.len(), threads, |index| {
        analyze_one(&files[index], extensions)
    });
    collect_ordered_results(items)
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

fn analyze_loaded(
    filename: &str,
    code: &str,
    extensions: &[Arc<dyn Extension>],
) -> (FileInformation, Option<String>) {
    match analyze_source_code_with_extensions(filename, code, extensions) {
        Ok(file) => (file, None),
        Err(error) => (
            FileInformation::new(filename, 0),
            Some(format!("Error: Fail to parse file '{filename}': {error}")),
        ),
    }
}

fn analyze_one(
    filename: &str,
    extensions: &[Arc<dyn Extension>],
) -> (FileInformation, Option<String>) {
    let code = match read_source(Path::new(filename)) {
        Ok(code) => code,
        Err(_) => {
            return (
                FileInformation::new(filename, 0),
                Some(format!("Error: Fail to read source file '{filename}'")),
            );
        }
    };
    analyze_loaded(filename, &code, extensions)
}
