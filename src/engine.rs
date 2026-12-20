use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::analyzer;
use crate::cache::AnalysisCache;
use crate::config::{CustomLanguageRule, ProjectConfig, ThresholdPreset};
use crate::discovery::{discover_candidate_paths, read_source_and_hash};
use crate::executor;
use crate::extension::Extension;
use crate::extensions::get_extensions;
use crate::git_diff::{collect_git_diff, GitDiffSelection};
use crate::model::FileInformation;
use crate::output;

/// Fluent, extensible builder for configuring and running `lizardrs` as a library.
#[derive(Clone)]
pub struct EngineBuilder {
    config: ProjectConfig,
    extension_names: Vec<String>,
    custom_extensions: Vec<Arc<dyn Extension>>,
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

    pub fn custom_language(mut self, rule: CustomLanguageRule) -> Self {
        self.config.custom_languages.push(rule);
        self
    }

    pub fn cache_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cache_dir = Some(dir.into());
        self
    }

    pub fn build(self) -> Result<Engine, String> {
        let mut extensions = get_extensions(&self.extension_names)?;
        extensions.extend(self.custom_extensions);
        let cache = match &self.cache_dir {
            Some(dir) => Some(AnalysisCache::open(dir, &self.extension_names)?),
            None => None,
        };
        let mut excludes = self.config.exclude_patterns.clone();
        excludes.extend(self.exclude_patterns);
        Ok(Engine {
            config: self.config,
            extensions,
            threads: self.threads,
            use_gitignore: self.use_gitignore,
            languages: self.languages,
            exclude_patterns: excludes,
            cache,
        })
    }
}

pub struct Engine {
    config: ProjectConfig,
    extensions: Vec<Arc<dyn Extension>>,
    threads: usize,
    use_gitignore: bool,
    languages: Vec<String>,
    exclude_patterns: Vec<String>,
    cache: Option<AnalysisCache>,
}

impl Engine {
    pub fn config(&self) -> &ProjectConfig {
        &self.config
    }

    pub fn analyze_source(&self, filename: &str, code: &str) -> Result<FileInformation, String> {
        if let Some(custom) = self.config.custom_language_for(filename) {
            return Ok(custom.analyze_source(filename, code));
        }
        analyzer::analyze_source_code_with_extensions(filename, code, &self.extensions)
    }

    pub fn analyze_paths(&self, paths: &[String]) -> Vec<FileInformation> {
        if self.cache.is_none() && self.config.custom_languages.is_empty() {
            return analyzer::analyze_paths_with_extensions_threads(
                paths,
                &self.exclude_patterns,
                &self.languages,
                self.use_gitignore,
                &self.extensions,
                self.threads,
            );
        }
        let mut candidates = discover_candidate_paths(
            paths,
            &self.exclude_patterns,
            &self.languages,
            self.use_gitignore,
        );
        // Also pick up explicit files matching custom languages
        for p in paths {
            let pb = PathBuf::from(p);
            if pb.is_file()
                && self.config.custom_language_for(p).is_some()
                && !candidates.iter().any(|c| c.path == *p)
            {
                candidates.push(crate::discovery::CandidateFile {
                    path: p.clone(),
                    dedup: false,
                });
            }
        }
        let can_use_cache = self.cache.is_some() && !self.extensions.iter().any(|e| e.needs_tokens());
        let items = executor::execute_indexed(candidates.len(), self.threads, |idx| {
            let path = &candidates[idx].path;
            let Ok((code, _)) = read_source_and_hash(Path::new(path)) else {
                return FileInformation::new(path, 0);
            };
            if can_use_cache {
                if let Some(cache) = &self.cache {
                    let key = cache.key_for(code.as_bytes());
                    if let Some(cached) = cache.get(&key, path) {
                        return cached;
                    }
                    let result = self
                        .analyze_source(path, &code)
                        .unwrap_or_else(|_| FileInformation::new(path, 0));
                    cache.put(&key, &result);
                    return result;
                }
            }
            self.analyze_source(path, &code)
                .unwrap_or_else(|_| FileInformation::new(path, 0))
        });
        let mut files = items;
        for ext in &self.extensions {
            ext.cross_file(&mut files);
        }
        files
    }

    pub fn analyze_git_diff(
        &self,
        repo_dir: &Path,
        base_ref: Option<&str>,
        diff_lines_only: bool,
    ) -> Result<(Vec<FileInformation>, GitDiffSelection), String> {
        let diff = collect_git_diff(repo_dir, base_ref)?;
        let paths = diff.file_paths();
        let mut files = if paths.is_empty() {
            Vec::new()
        } else {
            self.analyze_paths(&paths)
        };
        if diff_lines_only {
            diff.filter_functions(&mut files);
        }
        Ok((files, diff))
    }

    pub fn render_json(
        &self,
        files: &[FileInformation],
        cli_thresholds: &BTreeMap<String, i64>,
    ) -> String {
        output::modern::json_report(files, &self.config, cli_thresholds)
    }

    pub fn render_sarif(
        &self,
        files: &[FileInformation],
        cli_thresholds: &BTreeMap<String, i64>,
    ) -> String {
        output::modern::sarif_report(files, &self.config, cli_thresholds)
    }
}
