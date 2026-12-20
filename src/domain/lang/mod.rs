use crate::domain::context::AnalysisContext;
use crate::lex::Token;

pub type TokenizeFn = fn(&str) -> Vec<Token>;
pub type FilenameTokenizeFn = fn(&str, &str) -> Vec<Token>;
pub type AnalyzeFn = fn(&str, Vec<Token>, &mut AnalysisContext) -> Result<(), String>;

/// Immutable language descriptor and entrypoints for tokenization and structural analysis.
#[derive(Clone, Copy, Debug)]
pub struct ReaderSpec {
    pub extensions: &'static [&'static str],
    pub language_names: &'static [&'static str],
    pub conditions: &'static [&'static str],
    pub conditions_case_insensitive: bool,
    pub tokenize: TokenizeFn,
    pub tokenize_with_filename: Option<FilenameTokenizeFn>,
    pub analyze: AnalyzeFn,
}

impl ReaderSpec {
    pub fn tokenize_source(&self, filename: &str, source: &str) -> Vec<Token> {
        if let Some(tokenize) = self.tokenize_with_filename {
            return tokenize(filename, source);
        }
        (self.tokenize)(source)
    }

    #[inline]
    pub fn matches(&self, filename: &str) -> bool {
        crate::core::model::filename_has_extension(filename, self.extensions)
    }

    pub fn supports_language(&self, languages: &[String]) -> bool {
        languages.is_empty()
            || self
                .language_names
                .iter()
                .any(|name| languages.iter().any(|requested| requested == name))
    }
}

/// Public language metadata exposed to library users without leaking private reader internals.
#[derive(Clone, Copy, Debug)]
pub struct LanguageMeta {
    pub extensions: &'static [&'static str],
    pub language_names: &'static [&'static str],
    pub conditions: &'static [&'static str],
    pub conditions_case_insensitive: bool,
}

impl From<&ReaderSpec> for LanguageMeta {
    fn from(spec: &ReaderSpec) -> Self {
        Self {
            extensions: spec.extensions,
            language_names: spec.language_names,
            conditions: spec.conditions,
            conditions_case_insensitive: spec.conditions_case_insensitive,
        }
    }
}

/// Public extensible language adapter trait for registering custom Rust-implemented languages
/// with `EngineBuilder::with_language(...)`.
pub trait Language: Send + Sync {
    fn meta(&self) -> LanguageMeta;

    fn matches(&self, filename: &str) -> bool {
        crate::core::model::filename_has_extension(filename, self.meta().extensions)
    }

    fn analyze_source(
        &self,
        filename: &str,
        source: &str,
        context: &mut AnalysisContext,
    ) -> Result<(), String>;
}

pub(crate) mod brace;
pub(crate) mod common;
pub mod custom;
pub(crate) mod let_item;

pub(crate) mod clike;
pub(crate) mod js;
pub(crate) mod legacy;
pub(crate) mod script;
pub(crate) mod systems;

pub static READERS: &[&ReaderSpec] = &[
    &clike::reader::SPEC,
    &clike::java::SPEC,
    &clike::csharp::SPEC,
    &clike::go::SPEC,
    &systems::rust::SPEC,
    &script::python::SPEC,
    &js::javascript::SPEC,
    &js::javascript::TYPESCRIPT_SPEC,
    &js::javascript::TSX_SPEC,
    &clike::swift::SPEC,
    &clike::kotlin::SPEC,
    &clike::dart::SPEC,
    &script::php::SPEC,
    &script::ruby::SPEC,
    &script::lua::SPEC,
    &script::perl::SPEC,
    &clike::zig::SPEC,
    &systems::scala::SPEC,
    &systems::groovy::SPEC,
    &clike::solidity::SPEC,
    &script::gdscript::SPEC,
    &legacy::ttcn::SPEC,
    &clike::objc::SPEC,
    &legacy::erlang::SPEC,
    &legacy::fortran::SPEC,
    &legacy::st::SPEC,
    &script::r::SPEC,
    &legacy::plsql::SPEC,
    &legacy::cobol::SPEC,
    &legacy::ocaml::SPEC,
    &legacy::fsharp::SPEC,
    &script::gherkin::SPEC,
    &script::twig::SPEC,
    &js::vue::SPEC,
    &js::svelte::SPEC,
];

/// Returns metadata for all 35 built-in languages.
pub fn builtin_languages() -> Vec<LanguageMeta> {
    READERS.iter().copied().map(LanguageMeta::from).collect()
}

/// O(1) stack-lowercased extension lookup into the built-in language registry (zero heap allocation).
#[inline]
pub fn reader_for_filename(filename: &str) -> Option<&'static ReaderSpec> {
    const MAX_EXT_BYTES: usize = 16;
    let basename = filename.rsplit(['/', '\\']).next().unwrap_or(filename);
    if basename == "Jenkinsfile" {
        return Some(&systems::groovy::SPEC);
    }
    let (_, ext) = basename.rsplit_once('.')?;
    let bytes = ext.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_EXT_BYTES {
        return READERS
            .iter()
            .copied()
            .find(|reader| reader.matches(filename));
    }
    let mut lower = [0_u8; MAX_EXT_BYTES];
    for (dst, &b) in lower.iter_mut().zip(bytes) {
        *dst = b.to_ascii_lowercase();
    }
    match &lower[..bytes.len()] {
        b"c" | b"h" | b"cc" | b"hh" | b"cpp" | b"cxx" | b"hpp" => Some(&clike::reader::SPEC),
        b"java" => Some(&clike::java::SPEC),
        b"cs" => Some(&clike::csharp::SPEC),
        b"go" => Some(&clike::go::SPEC),
        b"rs" => Some(&systems::rust::SPEC),
        b"py" => Some(&script::python::SPEC),
        b"js" | b"cjs" | b"mjs" => Some(&js::javascript::SPEC),
        b"ts" => Some(&js::javascript::TYPESCRIPT_SPEC),
        b"tsx" | b"jsx" => Some(&js::javascript::TSX_SPEC),
        b"swift" => Some(&clike::swift::SPEC),
        b"kt" | b"kts" => Some(&clike::kotlin::SPEC),
        b"dart" => Some(&clike::dart::SPEC),
        b"php" => Some(&script::php::SPEC),
        b"rb" => Some(&script::ruby::SPEC),
        b"lua" => Some(&script::lua::SPEC),
        b"pl" | b"pm" => Some(&script::perl::SPEC),
        b"zig" => Some(&clike::zig::SPEC),
        b"scala" => Some(&systems::scala::SPEC),
        b"groovy" | b"gvy" | b"gy" | b"gsh" | b"gradle" => Some(&systems::groovy::SPEC),
        b"sol" => Some(&clike::solidity::SPEC),
        b"gd" => Some(&script::gdscript::SPEC),
        b"ttcn" | b"ttcnpp" => Some(&legacy::ttcn::SPEC),
        b"m" | b"mm" => Some(&clike::objc::SPEC),
        b"erl" | b"hrl" | b"es" | b"escript" => Some(&legacy::erlang::SPEC),
        b"f70" | b"f90" | b"f95" | b"f03" | b"f08" | b"f" | b"for" | b"ftn" | b"fpp" => {
            Some(&legacy::fortran::SPEC)
        }
        b"st" => Some(&legacy::st::SPEC),
        b"r" => Some(&script::r::SPEC),
        b"sql" | b"pks" | b"pkb" | b"pls" | b"plb" | b"pck" => Some(&legacy::plsql::SPEC),
        b"cbl" | b"cob" | b"cobol" => Some(&legacy::cobol::SPEC),
        b"ml" => Some(&legacy::ocaml::SPEC),
        b"fs" | b"fsx" => Some(&legacy::fsharp::SPEC),
        b"feature" => Some(&script::gherkin::SPEC),
        b"twig" => Some(&script::twig::SPEC),
        b"vue" => Some(&js::vue::SPEC),
        b"svelte" => Some(&js::svelte::SPEC),
        _ => None,
    }
}

pub fn fallback_reader() -> &'static ReaderSpec {
    &clike::reader::SPEC
}

pub(crate) fn analyze_direct(
    reader: &ReaderSpec,
    filename: &str,
    code: &str,
    token_buf: &mut crate::lex::buf::TokenBuf,
    context: &mut AnalysisContext,
) -> Option<Result<(), String>> {
    match reader.language_names.first().copied() {
        Some("cpp") => Some(clike::reader::analyze_direct(filename, code, context)),
        Some("rust") => Some(systems::rust::analyze_direct(filename, code, context)),
        Some("ruby") => Some(script::ruby::analyze_direct(
            filename, code, token_buf, context,
        )),
        _ => None,
    }
}
