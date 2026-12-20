use crate::analysis::AnalysisContext;
use crate::discovery::{
    discover_candidate_paths, read_source, read_source_and_hash, CandidateFile,
};
use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
struct IdentityHasher(u64);

impl Hasher for IdentityHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.wrapping_mul(0x517cc1b727220a95).wrapping_add(u64::from(b));
        }
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = i;
    }
}

type FastU64Set = HashSet<u64, BuildHasherDefault<IdentityHasher>>;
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
    if extensions.is_empty() {
        if let Some(result) = crate::reader::analyze_direct(reader, filename, code, &mut context) {
            result?;
        } else {
            let tokens = reader.tokenize_source(filename, code);
            (reader.analyze)(filename, tokens, &mut context)?;
        }
    } else {
        let mut tokens = reader.tokenize_source(filename, code);
        for extension in extensions {
            tokens = extension.preprocess_tokens(tokens, &mut context);
        }
        (reader.analyze)(filename, tokens, &mut context)?;
    }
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
    let candidates = discover_candidate_paths(paths, exclude_patterns, languages, use_gitignore);
    let mut result = analyze_candidates_per_file(&candidates, extensions, threads);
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
    let candidates = discover_candidate_paths(paths, exclude_patterns, languages, use_gitignore);
    let mut result = analyze_candidates_per_file(&candidates, extensions, threads);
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
            fn write(fd: i32, buf: *const std::ffi::c_void, count: usize) -> isize;
        }
        let mut msg = String::with_capacity(line.len() + 1);
        msg.push_str(line);
        msg.push('\n');
        let bytes = msg.as_bytes();
        // SAFETY: `bytes` points to valid memory of length `bytes.len()`.
        let _ = unsafe { write(2, bytes.as_ptr().cast::<std::ffi::c_void>(), bytes.len()) };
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

fn analyze_candidates_per_file(
    candidates: &[CandidateFile],
    extensions: &[Arc<dyn Extension>],
    threads: usize,
) -> Vec<FileInformation> {
    if threads <= 1 || candidates.len() <= 1 {
        let mut seen_hashes = FastU64Set::with_capacity_and_hasher(
            candidates.len(),
            BuildHasherDefault::default(),
        );
        let mut files = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            match read_source_and_hash(Path::new(&candidate.path)) {
                Ok((code, hash)) => {
                    if candidate.dedup {
                        if let Some(h) = hash {
                            if !seen_hashes.insert(h) {
                                continue;
                            }
                        }
                    }
                    let (file, error) = analyze_loaded(&candidate.path, &code, extensions);
                    if let Some(message) = error {
                        write_stderr_line(&message);
                    }
                    files.push(file);
                }
                Err(_) => {
                    write_stderr_line(&format!("Error: Fail to read source file '{}'", candidate.path));
                    files.push(FileInformation::new(&candidate.path, 0));
                }
            }
        }
        return files;
    }

    let items = executor::execute_indexed(candidates.len(), threads, |index| {
        let candidate = &candidates[index];
        match read_source_and_hash(Path::new(&candidate.path)) {
            Ok((code, hash)) => {
                let (file, error) = analyze_loaded(&candidate.path, &code, extensions);
                (file, error, hash, candidate.dedup)
            }
            Err(_) => (
                FileInformation::new(&candidate.path, 0),
                Some(format!("Error: Fail to read source file '{}'", candidate.path)),
                None,
                false,
            ),
        }
    });
    let mut seen_hashes = FastU64Set::with_capacity_and_hasher(
        candidates.len(),
        BuildHasherDefault::default(),
    );
    let mut files = Vec::with_capacity(items.len());
    for (file, error, hash, dedup) in items {
        if dedup {
            if let Some(h) = hash {
                if !seen_hashes.insert(h) {
                    continue;
                }
            }
        }
        if let Some(message) = error {
            write_stderr_line(&message);
        }
        files.push(file);
    }
    files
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
