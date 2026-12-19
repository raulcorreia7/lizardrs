use crate::analysis::AnalysisContext;
use crate::extension::Extension;
use crate::token::Token;
use std::sync::Arc;

pub mod boolcount;
pub mod duplicated_param_list;
pub mod duplicate;
pub mod exitcount;
pub mod gotocount;
pub mod nonstrict;
pub mod statementcount;

pub fn get_extensions(names: &[String]) -> Result<Vec<Arc<dyn Extension>>, String> {
    let mut result: Vec<Arc<dyn Extension>> = Vec::new();
    for name in names {
        let normalized = name.to_lowercase();
        let extension: Arc<dyn Extension> = match normalized.as_str() {
            "modified" => Arc::new(Modified),
            "boolcount" => Arc::new(boolcount::BoolCount::default()),
            "duplicated_param_list" => Arc::new(duplicated_param_list::DuplicatedParamList),
            "duplicate" => Arc::new(duplicate::Duplicate::default()),
            "exitcount" => Arc::new(exitcount::ExitCount),
            "gotocount" => Arc::new(gotocount::GotoCount),
            "nonstrict" => Arc::new(nonstrict::NonStrict),
            "statementcount" => Arc::new(statementcount::StatementCount),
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
        if token.text == "switch" {
            context.add_condition(1);
        } else if token.text == "case" {
            context.add_condition(-1);
        }
        Some(token)
    }
}
