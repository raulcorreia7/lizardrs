use crate::analysis::AnalysisContext;
use crate::token::Token;

pub type TokenizeFn = fn(&str) -> Vec<Token>;
pub type FilenameTokenizeFn = fn(&str, &str) -> Vec<Token>;
pub type AnalyzeFn = fn(&str, Vec<Token>, &mut AnalysisContext) -> Result<(), String>;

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

    pub fn matches(&self, filename: &str) -> bool {
        let Some((_, actual)) = filename.rsplit_once('.') else {
            return false;
        };
        self.extensions
            .iter()
            .any(|extension| actual.eq_ignore_ascii_case(extension))
    }

    pub fn supports_language(&self, languages: &[String]) -> bool {
        languages.is_empty()
            || self
                .language_names
                .iter()
                .any(|name| languages.iter().any(|requested| requested == name))
    }
}

pub static READERS: &[&ReaderSpec] = &[
    &clike::SPEC,
    &java::SPEC,
    &csharp::SPEC,
    &go::SPEC,
    &rust::SPEC,
    &python::SPEC,
    &javascript::SPEC,
    &javascript::TYPESCRIPT_SPEC,
    &javascript::TSX_SPEC,
    &swift::SPEC,
    &kotlin::SPEC,
    &dart::SPEC,
    &php::SPEC,
    &ruby::SPEC,
    &lua::SPEC,
    &perl::SPEC,
    &zig::SPEC,
    &scala::SPEC,
    &groovy::SPEC,
    &solidity::SPEC,
    &gdscript::SPEC,
    &ttcn::SPEC,
    &objc::SPEC,
    &erlang::SPEC,
    &fortran::SPEC,
    &st::SPEC,
    &r::SPEC,
    &plsql::SPEC,
    &cobol::SPEC,
    &ocaml::SPEC,
    &fsharp::SPEC,
    &gherkin::SPEC,
    &twig::SPEC,
    &vue::SPEC,
    &svelte::SPEC,
];

pub fn reader_for_filename(filename: &str) -> Option<&'static ReaderSpec> {
    if std::path::Path::new(filename)
        .file_name()
        .is_some_and(|name| name == "Jenkinsfile")
    {
        return Some(&groovy::SPEC);
    }
    READERS.iter().copied().find(|reader| reader.matches(filename))
}

pub fn fallback_reader() -> &'static ReaderSpec {
    &clike::SPEC
}

pub(crate) fn analyze_direct(
    reader: &ReaderSpec,
    filename: &str,
    code: &str,
    context: &mut AnalysisContext,
) -> Option<Result<(), String>> {
    match reader.language_names.first().copied() {
        Some("cpp") => Some(clike::analyze_direct(filename, code, context)),
        _ => None,
    }
}

pub(crate) mod brace;
mod clike_rvalue;
pub(crate) mod let_item;
pub(crate) mod markup;
pub mod clike;
pub mod common;
pub mod csharp;
pub mod go;
pub mod java;
pub mod javascript;
pub mod python;
pub mod rust;
pub mod swift;
pub mod kotlin;
pub mod dart;
pub mod php;
pub mod ruby;
pub mod lua;
pub mod perl;
pub mod zig;
pub mod scala;
pub mod groovy;
pub mod solidity;
pub mod gdscript;
pub mod ttcn;
pub mod objc;
pub mod erlang;
pub mod fortran;
pub mod st;
pub mod r;
pub mod plsql;
pub mod cobol;
pub mod ocaml;
pub mod fsharp;
pub mod gherkin;
pub mod twig;
pub mod vue;
pub mod svelte;
