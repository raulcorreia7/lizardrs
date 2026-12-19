use super::common::{
    code_token_count, is_code, matching_delimiter, next_code, parameter_tokens, previous_code,
};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["c", "cpp", "cc", "cxx", "h", "hh", "hpp"],
    language_names: &["cpp", "c"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "case", "?"],
    tokenize: tokenize_c_like,
    analyze,
};

struct PendingDeclaration {
    name: String,
    parameters: Vec<String>,
    start_line: i64,
    start_index: usize,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    analyze_impl(&[], tokens, context)
}

pub(crate) fn analyze_keywords(
    keywords: &[&str],
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    analyze_impl(keywords, tokens, context)
}

fn analyze_impl(
    keywords: &[&str],
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingDeclaration> = None;
    let mut pending_namespace = false;
    let mut namespace_name = String::new();
    let mut index = 0;

    while index < tokens.len() {
        let token = tokens[index].clone();
        if pending.is_none() {
            if keywords.is_empty() && token.text == "(" {
                pending = function_declaration(&tokens, index).map(|(name, end, start_index)| {
                    PendingDeclaration {
                        name,
                        parameters: parameter_tokens(&tokens[index + 1..end]),
                        start_line: context.current_line,
                        start_index,
                    }
                });
            } else if keywords.iter().any(|keyword| token.text == *keyword) {
                pending = keyword_declaration(&tokens, index).map(|(name, open, end, start_index)| {
                    PendingDeclaration {
                        name,
                        parameters: parameter_tokens(&tokens[open + 1..end]),
                        start_line: context.current_line,
                        start_index,
                    }
                });
            }
        }
        if is_code(&token) && is_namespace_keyword(&token.text) {
            pending_namespace = true;
            namespace_name.clear();
        } else if pending_namespace && is_code(&token) && token.text != "{" {
            if namespace_name.is_empty() {
                namespace_name = token.text.clone();
            }
        }

        if let Some(processed) = context.process_token(token) {
            match processed.text.as_str() {
                "{" => {
                    if let Some(declaration) = pending.take() {
                        let declaration_tokens = code_token_count(
                            &tokens[declaration.start_index..=index],
                        );
                        let actual_line = context.current_line;
                        context.current_line = declaration.start_line;
                        context.start_function(&declaration.name);
                        context.set_declaration_token_count(declaration_tokens);
                        context.current_line = actual_line;
                        context.add_to_long_name("(");
                        for parameter in declaration.parameters {
                            context.parameter(&parameter, None);
                        }
                        context.add_to_long_name(")");
                    } else if pending_namespace {
                        context.add_namespace(&namespace_name);
                        pending_namespace = false;
                    } else {
                        context.add_bare_nesting();
                    }
                }
                "}" => context.pop_nesting(),
                ";" => {
                    pending = None;
                    pending_namespace = false;
                }
                _ => {}
            }
        }
        index += 1;
    }
    Ok(())
}

fn function_declaration(tokens: &[Token], open: usize) -> Option<(String, usize, usize)> {
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let after = next_code(tokens, close + 1)?;
    if tokens[after].text != "{" && tokens[after].text != ";" {
        return None;
    }
    let name_index = previous_code(tokens, open)?;
    let name = &tokens[name_index].text;
    if is_control_keyword(name) || name.is_empty() || !is_code(&tokens[name_index]) {
        return None;
    }
    Some((name.clone(), close, name_index))
}

fn keyword_declaration(tokens: &[Token], keyword: usize) -> Option<(String, usize, usize, usize)> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) || tokens[name_index].text == "(" {
        return None;
    }
    let open = next_code(tokens, name_index + 1)?;
    if tokens[open].text != "(" {
        return None;
    }
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let after = next_code(tokens, close + 1)?;
    if tokens[after].text == ";" || super::brace::function_body_open(tokens, close).is_none() {
        return None;
    }
    Some((tokens[name_index].text.clone(), open, close, keyword))
}

fn is_control_keyword(token: &str) -> bool {
    matches!(
        token,
        "if" | "for" | "while" | "switch" | "catch" | "return" | "sizeof" | "else" | "do"
    )
}

fn is_namespace_keyword(token: &str) -> bool {
    matches!(token, "class" | "struct" | "namespace" | "union" | "interface")
}
