use crate::core::config::{CustomLanguageRule, ProjectConfig, ThresholdPreset};
use crate::core::error::LizardError;
use crate::core::model::FileInfo;
use crate::domain::ext::{Extension, ExtensionArtifact, get_extensions};
use crate::domain::lang::Language;
use crate::runtime::cache::{AnalysisCache, file_stat};
use crate::runtime::discovery::{CandidateFile, discover_candidate_paths};
use crate::runtime::executor;
use crate::runtime::git_diff::{GitDiffSelection, collect_git_diff};
use crate::runtime::pipeline::{
    FastU64Set, WorkerScratch, analyze_candidates, analyze_source_full, finalize_cross_file,
};
use std::hash::BuildHasherDefault;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Typed request for scanning one or more filesystem paths.
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct ScanRequest {
    pub paths: Vec<PathBuf>,
    pub languages: Vec<String>,
    pub exclude_patterns: Vec<String>,
    pub use_gitignore: bool,
    pub include_text_rows: bool,
}

impl Default for ScanRequest {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            languages: Vec::new(),
            exclude_patterns: Vec::new(),
            use_gitignore: true,
            include_text_rows: false,
        }
    }
}

impl ScanRequest {
    pub fn paths<I, P>(paths: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        Self {
            paths: paths.into_iter().map(Into::into).collect(),
            ..Self::default()
        }
    }

    pub fn languages<I, S>(mut self, languages: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.languages = languages.into_iter().map(Into::into).collect();
        self
    }

    pub fn exclude<I, S>(mut self, patterns: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.exclude_patterns = patterns.into_iter().map(Into::into).collect();
        self
    }

    pub fn use_gitignore(mut self, enabled: bool) -> Self {
        self.use_gitignore = enabled;
        self
    }

    pub fn include_text_rows(mut self, enabled: bool) -> Self {
        self.include_text_rows = enabled;
        self
    }
}

/// Complete, deterministic result of an analysis scan (pure value: zero side effects).
#[non_exhaustive]
#[derive(Clone, Debug, Default)]
pub struct ScanReport {
    pub files: Vec<FileInfo>,
    /// Populated only when `include_text_rows` is set AND an extension separates row snapshots
    /// (currently only `duplicated_param_list`). Otherwise renderers read `&report.files` directly.
    pub text_rows: Option<Vec<FileInfo>>,
    /// Side-channel outputs produced by extensions (`boolcount`, `duplicate`, `wordcount`, `dumpcomments`).
    pub artifacts: Vec<ExtensionArtifact>,
    /// Ordered per-file I/O or parse diagnostics.
    pub diagnostics: Vec<String>,
}

impl ScanReport {
    #[inline]
    pub fn rows(&self) -> &[FileInfo] {
        self.text_rows.as_deref().unwrap_or(&self.files)
    }
}

/// Fluent, shallow builder for constructing a reusable, thread-safe `Engine`.
#[derive(Clone)]
pub struct EngineBuilder {
    config: ProjectConfig,
    extension_names: Vec<String>,
    custom_extensions: Vec<Arc<dyn Extension>>,
    custom_languages: Vec<Arc<dyn Language>>,
    threads: usize,
    use_gitignore: bool,
    languages: Vec<String>,
    exclude_patterns: Vec<String>,
    cache_dir: Option<PathBuf>,
}

impl Default for EngineBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl EngineBuilder {
    pub fn new() -> Self {
        Self {
            config: ProjectConfig::default(),
            extension_names: Vec::new(),
            custom_extensions: Vec::new(),
            custom_languages: Vec::new(),
            threads: 1,
            use_gitignore: true,
            languages: Vec::new(),
            exclude_patterns: Vec::new(),
            cache_dir: None,
        }
    }

    pub fn preset(mut self, preset: ThresholdPreset) -> Self {
        self.config.preset = preset;
        self
    }

    pub fn config(mut self, config: ProjectConfig) -> Self {
        self.config = config;
        self
    }

    pub fn threads(mut self, threads: usize) -> Self {
        self.threads = threads.max(1);
        self
    }

    pub fn use_gitignore(mut self, enabled: bool) -> Self {
        self.use_gitignore = enabled;
        self
    }

    pub fn language(mut self, lang: impl Into<String>) -> Self {
        self.languages.push(lang.into());
        self
    }

    pub fn exclude(mut self, pattern: impl Into<String>) -> Self {
        self.exclude_patterns.push(pattern.into());
        self
    }

    pub fn extension_name(mut self, name: impl Into<String>) -> Self {
        self.extension_names.push(name.into());
        self
    }

    pub fn with_extension(mut self, ext: Arc<dyn Extension>) -> Self {
        self.custom_extensions.push(ext);
        self
    }

    pub fn with_language(mut self, lang: Arc<dyn Language>) -> Self {
        self.custom_languages.push(lang);
        self
    }

    pub fn custom_language(mut self, rule: CustomLanguageRule) -> Self {
        self.config.custom_languages.push(rule);
        self
    }

    pub fn cache_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cache_dir = Some(dir.into());
        self
    }

    pub fn build(self) -> Result<Engine, LizardError> {
        let mut extensions =
            get_extensions(&self.extension_names).map_err(LizardError::UnknownExtension)?;
        extensions.extend(self.custom_extensions);
        extensions.sort_by_key(|ext| ext.ordering_index());
        let cache = match &self.cache_dir {
            Some(dir) => Some(Mutex::new(
                AnalysisCache::open(dir, &self.extension_names).map_err(LizardError::Cache)?,
            )),
            None => None,
        };
        let mut excludes = self.config.exclude_patterns.clone();
        excludes.extend(self.exclude_patterns);
        Ok(Engine {
            config: self.config,
            extensions,
            custom_languages: self.custom_languages,
            threads: self.threads,
            use_gitignore: self.use_gitignore,
            languages: self.languages,
            exclude_patterns: excludes,
            cache,
        })
    }
}

/// Reusable, stateless-extension analysis engine serving CLI, library, benchmarks, and FFI.
pub struct Engine {
    config: ProjectConfig,
    extensions: Vec<Arc<dyn Extension>>,
    custom_languages: Vec<Arc<dyn Language>>,
    threads: usize,
    use_gitignore: bool,
    languages: Vec<String>,
    exclude_patterns: Vec<String>,
    cache: Option<Mutex<AnalysisCache>>,
}

impl Default for Engine {
    fn default() -> Self {
        EngineBuilder::new()
            .build()
            .expect("default engine build cannot fail")
    }
}

impl Engine {
    pub fn builder() -> EngineBuilder {
        EngineBuilder::new()
    }

    pub fn config(&self) -> &ProjectConfig {
        &self.config
    }

    pub fn extensions(&self) -> &[Arc<dyn Extension>] {
        &self.extensions
    }

    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Analyzes a single in-memory source buffer with all configured extensions and custom languages.
    pub fn analyze_source(&self, filename: &str, code: &str) -> Result<FileInfo, LizardError> {
        analyze_source_full(
            filename,
            code,
            &self.extensions,
            &self.custom_languages,
            &self.config.custom_languages,
        )
        .map_err(LizardError::Parse)
    }

    /// Scans filesystem paths according to `request`, applying discovery, caching, deduplication,
    /// deterministic parallel analysis, and cross-file extensions.
    pub fn scan(&self, request: &ScanRequest) -> Result<ScanReport, LizardError> {
        let path_strings: Vec<String> = request
            .paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let languages = if request.languages.is_empty() {
            &self.languages
        } else {
            &request.languages
        };
        let mut excludes = self.exclude_patterns.clone();
        excludes.extend(request.exclude_patterns.iter().cloned());
        let use_gitignore = self.use_gitignore && request.use_gitignore;

        let mut candidates =
            discover_candidate_paths(&path_strings, &excludes, languages, use_gitignore);

        if !self.config.custom_languages.is_empty() || !self.custom_languages.is_empty() {
            for p in &path_strings {
                let pb = Path::new(p);
                let matches_custom = self.config.custom_language_for(p).is_some()
                    || self.custom_languages.iter().any(|l| l.matches(p));
                if pb.is_file() && matches_custom && !candidates.iter().any(|c| c.path == *p) {
                    candidates.push(CandidateFile {
                        path: p.clone(),
                        dedup: false,
                    });
                }
            }
        }

        if self.cache.is_none() {
            let out = analyze_candidates(
                &candidates,
                &self.extensions,
                &self.custom_languages,
                &self.config.custom_languages,
                self.threads,
                request.include_text_rows,
            );
            return Ok(ScanReport {
                files: out.files,
                text_rows: out.text_rows,
                artifacts: out.artifacts,
                diagnostics: out.diagnostics,
            });
        }

        Ok(self.scan_cached(&candidates, request.include_text_rows))
    }

    /// Convenience wrapper analyzing paths using the engine's configured filters.
    pub fn analyze_paths(&self, paths: &[String]) -> Vec<FileInfo> {
        let req = ScanRequest::paths(paths).use_gitignore(self.use_gitignore);
        self.scan(&req).map(|r| r.files).unwrap_or_default()
    }

    /// Analyzes only files modified in git relative to `base_ref` (or working tree vs HEAD),
    /// optionally filtering functions to those overlapping changed diff hunks.
    pub fn scan_git_diff(
        &self,
        repo_dir: &Path,
        base_ref: Option<&str>,
        diff_lines_only: bool,
    ) -> Result<(ScanReport, GitDiffSelection), LizardError> {
        let diff = collect_git_diff(repo_dir, base_ref).map_err(LizardError::Git)?;
        let paths = diff.file_paths();
        if paths.is_empty() {
            return Ok((ScanReport::default(), diff));
        }
        let mut report = self.scan(&ScanRequest::paths(paths))?;
        if diff_lines_only {
            diff.filter_functions(&mut report.files);
            if let Some(rows) = &mut report.text_rows {
                diff.filter_functions(rows);
            }
        }
        Ok((report, diff))
    }

    fn scan_cached(&self, candidates: &[CandidateFile], include_text_rows: bool) -> ScanReport {
        let active_cache = if self.extensions.iter().any(|e| e.needs_tokens()) {
            None
        } else {
            self.cache.as_ref()
        };
        let mut results: Vec<Option<CachedSlot>> = vec![None; candidates.len()];
        let misses = lookup_cached_hits(active_cache, candidates, &mut results);
        if !misses.is_empty() {
            self.compute_and_store_misses(active_cache, candidates, &misses, &mut results);
        }
        let (files, diagnostics) = dedup_ordered_slots(results);
        let out = finalize_cross_file(files, diagnostics, &self.extensions, include_text_rows);
        ScanReport {
            files: out.files,
            text_rows: out.text_rows,
            artifacts: out.artifacts,
            diagnostics: out.diagnostics,
        }
    }

    fn compute_and_store_misses(
        &self,
        active_cache: Option<&Mutex<AnalysisCache>>,
        candidates: &[CandidateFile],
        misses: &[(usize, u64, u128)],
        results: &mut [Option<CachedSlot>],
    ) {
        let computed = executor::execute_indexed_with_scratch(
            misses.len(),
            self.threads,
            WorkerScratch::new,
            |m_idx, scratch| {
                let (idx, size, mtime_ns) = misses[m_idx];
                let candidate = &candidates[idx];
                let slot = self.analyze_candidate_with_scratch(candidate, scratch);
                scratch.source_buf.trim_if_oversized();
                (idx, size, mtime_ns, slot)
            },
        );
        if let Some(cache_lock) = active_cache {
            let mut cache = cache_lock.lock().expect("cache lock");
            for (idx, size, mtime_ns, slot) in computed {
                if slot.3.is_none()
                    && let Some(h) = slot.1
                {
                    cache.insert(
                        candidates[idx].path.clone(),
                        size,
                        mtime_ns,
                        h,
                        slot.0.clone(),
                    );
                }
                results[idx] = Some(slot);
            }
            cache.flush();
        } else {
            for (idx, _, _, slot) in computed {
                results[idx] = Some(slot);
            }
        }
    }

    fn analyze_candidate_with_scratch(
        &self,
        candidate: &CandidateFile,
        scratch: &mut WorkerScratch,
    ) -> CachedSlot {
        match scratch
            .source_buf
            .read_and_decode(Path::new(&candidate.path), true)
        {
            Ok((code, hash)) => match self.analyze_source(&candidate.path, code) {
                Ok(file) => (file, hash, candidate.dedup, None),
                Err(err) => (
                    FileInfo::new(candidate.path.as_str(), 0),
                    hash,
                    candidate.dedup,
                    Some(format!(
                        "Error: Fail to parse file '{}': {err}",
                        candidate.path
                    )),
                ),
            },
            Err(_) => (
                FileInfo::new(candidate.path.as_str(), 0),
                None,
                false,
                Some(format!(
                    "Error: Fail to read source file '{}'",
                    candidate.path
                )),
            ),
        }
    }
}

type CachedSlot = (FileInfo, Option<u64>, bool, Option<String>);

fn lookup_cached_hits(
    active_cache: Option<&Mutex<AnalysisCache>>,
    candidates: &[CandidateFile],
    results: &mut [Option<CachedSlot>],
) -> Vec<(usize, u64, u128)> {
    let Some(cache_lock) = active_cache else {
        return (0..candidates.len()).map(|idx| (idx, 0, 0)).collect();
    };
    let mut cache = cache_lock.lock().expect("cache lock");
    let mut stat_hits = Vec::new();
    let mut misses = Vec::new();
    for (idx, candidate) in candidates.iter().enumerate() {
        let Some((size, mtime_ns)) = file_stat(Path::new(&candidate.path)) else {
            misses.push((idx, 0, 0));
            continue;
        };
        if cache
            .lookup_by_stat(&candidate.path, size, mtime_ns)
            .is_some()
        {
            stat_hits.push((idx, size, mtime_ns));
        } else {
            misses.push((idx, size, mtime_ns));
        }
    }
    let zero_clone = misses.is_empty();
    for (idx, size, mtime_ns) in stat_hits {
        let candidate = &candidates[idx];
        let entry = if zero_clone {
            cache.take_by_stat(&candidate.path, size, mtime_ns)
        } else {
            cache
                .lookup_by_stat(&candidate.path, size, mtime_ns)
                .map(|(f, h)| (f.clone(), h))
        };
        if let Some((file, hash)) = entry {
            results[idx] = Some((file, Some(hash), candidate.dedup, None));
        }
    }
    misses
}

fn dedup_ordered_slots(results: Vec<Option<CachedSlot>>) -> (Vec<FileInfo>, Vec<String>) {
    let mut seen_hashes =
        FastU64Set::with_capacity_and_hasher(results.len(), BuildHasherDefault::default());
    let mut files = Vec::with_capacity(results.len());
    let mut diagnostics = Vec::new();
    for (file, hash, dedup, err) in results.into_iter().flatten() {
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
    (files, diagnostics)
}
