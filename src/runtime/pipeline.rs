use crate::core::config::CustomLanguageRule;
use crate::core::model::FileInfo;
use crate::domain::context::{AnalysisContext, TokenHook};
use crate::domain::ext::{Extension, ExtensionArtifact, as_token_hook};
use crate::domain::lang::custom::analyze_custom_rule;
use crate::domain::lang::{Language, analyze_direct, fallback_reader, reader_for_filename};
use crate::lex::buf::TokenBuf;
use crate::lex::scan::SourceBuffer;
use crate::runtime::discovery::CandidateFile;
use crate::runtime::executor;
use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};
use std::path::Path;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct IdentityHasher(u64);

impl Hasher for IdentityHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self
                .0
                .wrapping_mul(0x517cc1b727220a95)
                .wrapping_add(u64::from(b));
        }
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = i;
    }
}

pub(crate) type FastU64Set = HashSet<u64, BuildHasherDefault<IdentityHasher>>;

/// Reusable per-worker scratch buffers (one instance per worker thread).
pub struct WorkerScratch {
    pub source_buf: SourceBuffer,
    pub token_buf: TokenBuf,
}

impl WorkerScratch {
    pub fn new() -> Self {
        Self {
            source_buf: SourceBuffer::new(),
            token_buf: TokenBuf::new(),
        }
    }
}

impl Default for WorkerScratch {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn analyze_source_full(
    filename: &str,
    code: &str,
    extensions: &[Arc<dyn Extension>],
    custom_languages: &[Arc<dyn Language>],
    custom_rules: &[CustomLanguageRule],
) -> Result<FileInfo, String> {
    let mut token_buf = TokenBuf::new();
    analyze_source_with_buf(
        filename,
        code,
        extensions,
        custom_languages,
        custom_rules,
        &mut token_buf,
    )
}

pub(crate) fn analyze_source_with_buf(
    filename: &str,
    code: &str,
    extensions: &[Arc<dyn Extension>],
    custom_languages: &[Arc<dyn Language>],
    custom_rules: &[CustomLanguageRule],
    token_buf: &mut TokenBuf,
) -> Result<FileInfo, String> {
    if let Some(custom_lang) = custom_languages.iter().find(|lang| lang.matches(filename)) {
        let meta = custom_lang.meta();
        let mut context = AnalysisContext::new(filename, meta.language_names, meta.conditions);
        context.conditions_case_insensitive = meta.conditions_case_insensitive;
        let hooks: Vec<Arc<dyn TokenHook>> = extensions.iter().map(as_token_hook).collect();
        context.hooks = hooks;
        context.record_tokens = extensions.iter().any(|ext| ext.needs_tokens());
        for ext in extensions {
            ext.start_file(&mut context);
        }
        custom_lang.analyze_source(filename, code, &mut context)?;
        for ext in extensions {
            ext.end_file(&mut context);
        }
        let mut file = context.finish();
        apply_extension_defaults(&mut file, extensions);
        for ext in extensions {
            ext.process_file(&mut file);
        }
        return Ok(file);
    }

    if let Some(rule) = custom_rules.iter().find(|r| r.matches_filename(filename)) {
        let mut file = analyze_custom_rule(rule, filename, code);
        apply_extension_defaults(&mut file, extensions);
        for ext in extensions {
            ext.process_file(&mut file);
        }
        return Ok(file);
    }

    let reader = reader_for_filename(filename).unwrap_or_else(fallback_reader);
    let mut context = AnalysisContext::new(filename, reader.language_names, reader.conditions);
    context.conditions_case_insensitive = reader.conditions_case_insensitive;
    if !extensions.is_empty() {
        context.hooks = extensions.iter().map(as_token_hook).collect();
        context.record_tokens = extensions.iter().any(|ext| ext.needs_tokens());
    }
    for extension in extensions {
        extension.start_file(&mut context);
    }
    if extensions.is_empty() {
        if let Some(result) = analyze_direct(reader, filename, code, token_buf, &mut context) {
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

pub(crate) fn apply_extension_defaults(file: &mut FileInfo, extensions: &[Arc<dyn Extension>]) {
    for extension in extensions {
        for column in extension.columns() {
            if let Some(default) = column.default {
                for function in &mut file.function_list {
                    if function.metric(&column.name).is_none() {
                        function.set_metric(&column.name, default.clone());
                    }
                }
            }
        }
    }
}

pub(crate) struct PipelineOutput {
    pub files: Vec<FileInfo>,
    pub text_rows: Option<Vec<FileInfo>>,
    pub artifacts: Vec<ExtensionArtifact>,
    pub diagnostics: Vec<String>,
}

pub(crate) fn analyze_candidates(
    candidates: &[CandidateFile],
    extensions: &[Arc<dyn Extension>],
    custom_languages: &[Arc<dyn Language>],
    custom_rules: &[CustomLanguageRule],
    threads: usize,
    include_text_rows: bool,
) -> PipelineOutput {
    let mut files = Vec::with_capacity(candidates.len());
    let mut diagnostics = Vec::new();
    let mut seen_hashes =
        FastU64Set::with_capacity_and_hasher(candidates.len(), BuildHasherDefault::default());

    if threads <= 1 || candidates.len() <= 1 {
        let mut scratch = WorkerScratch::new();
        for candidate in candidates {
            match scratch
                .source_buf
                .read_and_decode(Path::new(&candidate.path), candidate.dedup)
            {
                Ok((code, hash)) => {
                    if candidate.dedup
                        && let Some(h) = hash
                        && !seen_hashes.insert(h)
                    {
                        continue;
                    }
                    let (file, err) = analyze_loaded(
                        &candidate.path,
                        code,
                        extensions,
                        custom_languages,
                        custom_rules,
                        &mut scratch.token_buf,
                    );
                    if let Some(msg) = err {
                        diagnostics.push(msg);
                    }
                    files.push(file);
                    scratch.source_buf.trim_if_oversized();
                    scratch.token_buf.trim_if_oversized();
                }
                Err(_) => {
                    diagnostics.push(format!(
                        "Error: Fail to read source file '{}'",
                        candidate.path
                    ));
                    files.push(FileInfo::new(candidate.path.as_str(), 0));
                }
            }
        }
    } else {
        let items = executor::execute_indexed_with_scratch(
            candidates.len(),
            threads,
            WorkerScratch::new,
            |index, scratch| {
                let candidate = &candidates[index];
                let res = match scratch
                    .source_buf
                    .read_and_decode(Path::new(&candidate.path), candidate.dedup)
                {
                    Ok((code, hash)) => {
                        let (file, err) = analyze_loaded(
                            &candidate.path,
                            code,
                            extensions,
                            custom_languages,
                            custom_rules,
                            &mut scratch.token_buf,
                        );
                        (file, err, hash, candidate.dedup)
                    }
                    Err(_) => (
                        FileInfo::new(candidate.path.as_str(), 0),
                        Some(format!(
                            "Error: Fail to read source file '{}'",
                            candidate.path
                        )),
                        None,
                        false,
                    ),
                };
                scratch.source_buf.trim_if_oversized();
                scratch.token_buf.trim_if_oversized();
                res
            },
        );
        for (file, err, hash, dedup) in items {
            if dedup
                && let Some(h) = hash
                && !seen_hashes.insert(h)
            {
                continue;
            }
            if let Some(msg) = err {
                diagnostics.push(msg);
            }
            files.push(file);
        }
    }

    finalize_cross_file(files, diagnostics, extensions, include_text_rows)
}

pub(crate) fn finalize_cross_file(
    mut files: Vec<FileInfo>,
    diagnostics: Vec<String>,
    extensions: &[Arc<dyn Extension>],
    include_text_rows: bool,
) -> PipelineOutput {
    let mut artifacts = Vec::new();
    let needs_rows = include_text_rows && extensions.iter().any(|ext| ext.separates_text_rows());
    let mut text_rows: Option<Vec<FileInfo>> = None;

    for ext in extensions {
        if needs_rows {
            let (rows, artifact) = ext.cross_file_rows(&mut files);
            if let Some(r) = rows {
                text_rows = Some(r);
            }
            if let Some(a) = artifact {
                artifacts.push(a);
            }
        } else if let Some(a) = ext.cross_file(&mut files) {
            artifacts.push(a);
        }
    }

    PipelineOutput {
        files,
        text_rows,
        artifacts,
        diagnostics,
    }
}

fn analyze_loaded(
    filename: &str,
    code: &str,
    extensions: &[Arc<dyn Extension>],
    custom_languages: &[Arc<dyn Language>],
    custom_rules: &[CustomLanguageRule],
    token_buf: &mut TokenBuf,
) -> (FileInfo, Option<String>) {
    match analyze_source_with_buf(
        filename,
        code,
        extensions,
        custom_languages,
        custom_rules,
        token_buf,
    ) {
        Ok(file) => (file, None),
        Err(error) => (
            FileInfo::new(filename, 0),
            Some(format!("Error: Fail to parse file '{filename}': {error}")),
        ),
    }
}
