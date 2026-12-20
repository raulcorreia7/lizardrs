//! `lizardrs` - Zero-dependency Rust 1:1 reimplementation and modern extension of `lizard 1.26.2`.
//!
//! Organized into five strict acyclic layers (`core -> lex -> domain -> runtime -> surface`),
//! with a shallow public facade exposing `Engine`, `EngineBuilder`, `ScanRequest`, `ScanReport`,
//! `FileInfo`, `FunctionInfo`, `MetricValue`, `ProjectConfig`, `Extension`, `Language`, `Executor`,
//! `CacheStore`, and `output` renderers.

pub(crate) mod core;
pub(crate) mod domain;
pub(crate) mod lex;
pub(crate) mod runtime;
pub(crate) mod surface;

/// Implemented `lizard` compatibility version.
pub const VERSION: &str = core::VERSION;

// ── Layer 0: Core Data, Configuration, Errors ──
pub use crate::core::config::{
    CustomBlockStyle, CustomLanguageRule, LanguageThresholds, ProjectConfig, ThresholdPreset,
};
pub use crate::core::error::LizardError;
pub use crate::core::model::{
    AllResult, ExtraMetrics, FileInfo, ForgivenMetrics, FunctionInfo, MetricValue,
};
pub use crate::core::token_meta::{SoftKeyword, SourceToken, TokenKind};

// ── Layer 2: Domain Extensibility Contracts ──
pub use crate::domain::context::{AnalysisContext, ConditionSet, Nesting, TokenHook};
pub use crate::domain::ext::{
    detect_duplicates, detect_duplicates_with_threshold, get_extensions, has_extension,
    CodeSnippet, Column, DuplicateReport, Extension, ExtensionArtifact,
};
pub use crate::domain::lang::{
    builtin_languages, fallback_reader, reader_for_filename, Language, LanguageMeta, ReaderSpec,
};

// ── Layer 3: Runtime Engine, Discovery, Execution, Cache, Git Diff ──
pub use crate::runtime::cache::{file_stat, AnalysisCache, CacheStore};
pub use crate::runtime::discovery::{
    discover_candidate_paths, discover_source_files, fnmatch, get_all_source_files, read_source,
    CandidateFile, DiscoveredFile,
};
pub use crate::runtime::engine::{Engine, EngineBuilder, ScanReport, ScanRequest};
pub use crate::runtime::executor::{
    available_parallelism, execute_indexed, execute_indexed_with_scratch, Executor,
    ParallelExecutor, SerialExecutor,
};
pub use crate::runtime::git_diff::{collect_git_diff, parse_unified_diff, GitDiffSelection};
pub use crate::runtime::pipeline::WorkerScratch;

// ── Layer 4: Output, CLI, Benchmark, Optional C ABI ──
pub use crate::surface::bench::{
    run as run_benchmark, BenchmarkConfig, BenchmarkResult, CSV_HEADER as BENCHMARK_CSV_HEADER,
};
pub use crate::surface::cli::{main as cli_main, run as run_cli, validate_cli_args};
pub use crate::surface::output::{
    self, render_report, OutputItem, OutputScheme, RenderedReport, Renderer, ReportFormat,
    ReportOptions,
};

#[cfg(feature = "ffi")]
pub use crate::surface::ffi;
