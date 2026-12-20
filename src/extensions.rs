use crate::analysis::AnalysisContext;
use crate::extension::Extension;
use crate::token::{SoftKeyword, Token};
use std::sync::Arc;

pub mod boolcount;
pub mod cognitive;
mod cognitive_profile;
pub mod complextags;
pub mod cpre;
pub mod dependencycount;
pub mod dumpcomments;
pub mod duplicated_param_list;
pub mod duplicate;
pub mod exitcount;
pub mod gotocount;
pub mod halstead;
pub mod ignoreassert;
pub mod io;
pub mod mccabe;
pub mod nd;
pub mod nonstrict;
pub mod outside;
pub mod ns;
pub mod statementcount;
pub mod wordcount;

pub fn get_extensions(names: &[String]) -> Result<Vec<Arc<dyn Extension>>, String> {
    let mut result: Vec<Arc<dyn Extension>> = Vec::new();
    for name in names {
        let normalized = name.to_lowercase();
        let extension: Arc<dyn Extension> = match normalized.as_str() {
            "modified" => Arc::new(Modified),
            "boolcount" => Arc::new(boolcount::BoolCount::default()),
            "cognitive" => Arc::new(cognitive::Cognitive),
            "complextags" => Arc::new(complextags::ComplexTags),
            "cpre" => Arc::new(cpre::CPre),
            "dependencycount" => Arc::new(dependencycount::DependencyCount),
            "dumpcomments" => Arc::new(dumpcomments::DumpComments),
            "duplicated_param_list" => Arc::new(duplicated_param_list::DuplicatedParamList),
            "duplicate" => Arc::new(duplicate::Duplicate::default()),
            "exitcount" => Arc::new(exitcount::ExitCount),
            "gotocount" => Arc::new(gotocount::GotoCount),
            "halstead" => Arc::new(halstead::Halstead),
            "ignoreassert" => Arc::new(ignoreassert::IgnoreAssert),
            "io" => Arc::new(io::FanInOut),
            "mccabe" => Arc::new(mccabe::McCabe),
            "nd" => {
                let modified = names.iter().position(|name| name.eq_ignore_ascii_case("modified"));
                let nd = names.iter().position(|name| name.eq_ignore_ascii_case("nd"));
                Arc::new(nd::NestingDepth::new(
                    modified.is_some(),
                    matches!((modified, nd), (Some(modified), Some(nd)) if modified < nd),
                ))
            }
            "nonstrict" => Arc::new(nonstrict::NonStrict),
            "outside" => Arc::new(outside::Outside),
            "ns" => Arc::new(ns::NestedStructures),
            "statementcount" => Arc::new(statementcount::StatementCount),
            "wordcount" => Arc::new(wordcount::WordCount::default()),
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
