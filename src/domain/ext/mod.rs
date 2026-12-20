use crate::core::token_meta::SoftKeyword;
use crate::domain::context::{AnalysisContext, TokenHook};
use crate::lex::Token;
use std::sync::Arc;

pub(crate) mod boolcount;
pub(crate) mod cognitive;
mod cognitive_profile;
pub(crate) mod complextags;
pub mod contract;
pub(crate) mod cpre;
pub(crate) mod dependencycount;
pub(crate) mod dumpcomments;
pub(crate) mod duplicate;
pub(crate) mod duplicated_param_list;
pub(crate) mod exitcount;
pub(crate) mod gotocount;
pub(crate) mod halstead;
pub(crate) mod ignoreassert;
pub(crate) mod io;
pub(crate) mod mccabe;
pub(crate) mod nd;
pub(crate) mod nonstrict;
pub(crate) mod ns;
pub(crate) mod outside;
pub(crate) mod statementcount;
pub(crate) mod wordcount;

pub use contract::{CodeSnippet, Column, DuplicateReport, Extension, ExtensionArtifact};
pub use duplicate::{detect_duplicates, detect_duplicates_with_threshold};

struct ExtensionTokenHook(Arc<dyn Extension>);

impl TokenHook for ExtensionTokenHook {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn ordering_index(&self) -> usize {
        self.0.ordering_index()
    }

    fn process_token(&self, token: Token, context: &mut AnalysisContext) -> Option<Token> {
        self.0.process_token(token, context)
    }
}

pub(crate) fn as_token_hook(extension: &Arc<dyn Extension>) -> Arc<dyn TokenHook> {
    Arc::new(ExtensionTokenHook(Arc::clone(extension)))
}

pub fn get_extensions(names: &[String]) -> Result<Vec<Arc<dyn Extension>>, String> {
    let mut result: Vec<Arc<dyn Extension>> = Vec::new();
    for name in names {
        let normalized = name.to_lowercase();
        let extension: Arc<dyn Extension> = match normalized.as_str() {
            "modified" => Arc::new(Modified),
            "boolcount" => Arc::new(boolcount::BoolCount),
            "cognitive" => Arc::new(cognitive::Cognitive),
            "complextags" => Arc::new(complextags::ComplexTags),
            "cpre" => Arc::new(cpre::CPre),
            "dependencycount" => Arc::new(dependencycount::DependencyCount),
            "dumpcomments" => Arc::new(dumpcomments::DumpComments),
            "duplicated_param_list" => Arc::new(duplicated_param_list::DuplicatedParamList),
            "duplicate" => Arc::new(duplicate::Duplicate),
            "exitcount" => Arc::new(exitcount::ExitCount),
            "gotocount" => Arc::new(gotocount::GotoCount),
            "halstead" => Arc::new(halstead::Halstead),
            "ignoreassert" => Arc::new(ignoreassert::IgnoreAssert),
            "io" => Arc::new(io::FanInOut),
            "mccabe" => Arc::new(mccabe::McCabe),
            "nd" => {
                let modified = names
                    .iter()
                    .position(|name| name.eq_ignore_ascii_case("modified"));
                let nd = names
                    .iter()
                    .position(|name| name.eq_ignore_ascii_case("nd"));
                Arc::new(nd::NestingDepth::new(
                    modified.is_some(),
                    matches!((modified, nd), (Some(modified), Some(nd)) if modified < nd),
                ))
            }
            "nonstrict" => Arc::new(nonstrict::NonStrict),
            "outside" => Arc::new(outside::Outside),
            "ns" => Arc::new(ns::NestedStructures),
            "statementcount" => Arc::new(statementcount::StatementCount),
            "wordcount" => Arc::new(wordcount::WordCount),
            _ => return Err(format!("Unknown extension '{name}'")),
        };
        result.push(extension);
    }
    result.sort_by_key(|extension| extension.ordering_index());
    Ok(result)
}

pub fn has_extension(extensions: &[Arc<dyn Extension>], name: &str) -> bool {
    extensions
        .iter()
        .any(|extension| extension.name().eq_ignore_ascii_case(name))
}

struct Modified;

impl Extension for Modified {
    fn name(&self) -> &str {
        "modified"
    }

    fn process_token(&self, token: Token, context: &mut AnalysisContext) -> Option<Token> {
        if token.member_name {
            return Some(token);
        }
        match token.soft_keyword {
            SoftKeyword::Match => {
                context.add_condition(1);
                context.add_nd_condition(1);
            }
            SoftKeyword::Case => {
                context.add_condition(-1);
                context.add_nd_condition(-1);
            }
            SoftKeyword::None => {
                if token.text == "switch" {
                    context.add_condition(1);
                    context.add_nd_condition(1);
                } else if token.text == "case" && context.conditions.contains("case") {
                    context.add_condition(-1);
                    context.add_nd_condition(-1);
                }
            }
        }
        Some(token)
    }
}
