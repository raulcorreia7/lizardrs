use super::common::{code_token_count, is_code, matching_delimiter, next_code, parameter_tokens};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_script, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["py"],
    language_names: &["python"],
    conditions: &["if", "elif", "for", "while", "except", "finally", "and", "or"],
    tokenize: tokenize_script,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

struct PendingFunction {
    name_index: usize,
    open: usize,
    close: usize,
    colon: usize,
    start_line: i64,
    indent: usize,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    analyze_keyword("def", tokens, context)
}

pub(crate) fn analyze_keyword(
    keyword: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingFunction> = None;
    let mut function_indents: Vec<usize> = Vec::new();
    let mut at_line_start = true;
    let mut indentation = 0usize;
    let mut line_indentation = 0usize;
    let mut line_has_code = false;
    let mut index = 0;

    while index < tokens.len() {
        let token = tokens[index].clone();
        if token.is_newline() {
            context.current_indent = 0;
            let _ = context.process_token(token);
            at_line_start = true;
            indentation = 0;
            line_has_code = false;
            index += 1;
            continue;
        }
        if at_line_start && token.is_whitespace() {
            indentation += whitespace_width(&token.text);
            context.current_indent = indentation;
            let _ = context.process_token(token);
            index += 1;
            continue;
        }

        let first_on_line = at_line_start;
        if first_on_line {
            line_indentation = indentation;
            context.current_indent = line_indentation;
            at_line_start = false;
        }
        let first_code = first_on_line && !line_has_code && is_code(&token);
        if first_code {
            line_has_code = true;
            while function_indents
                .last()
                .is_some_and(|parent| line_indentation <= *parent)
            {
                context.pop_nesting();
                function_indents.pop();
            }
        }

        if first_code && token.text == keyword {
            if let Some(declaration) = python_declaration(&tokens, index, line_indentation, context.current_line) {
                pending = Some(declaration);
            }
        }

        let _ = context.process_token(token);

        if let Some(declaration) = pending.take() {
            if index == declaration.colon {
                let declaration_tokens = code_token_count(
                    &tokens[declaration.name_index..=declaration.colon],
                );
                let actual_line = context.current_line;
                context.current_line = declaration.start_line;
                context.start_function(&tokens[declaration.name_index].text);
                context.set_declaration_token_count(declaration_tokens);
                context.current_line = actual_line;
                context.add_to_long_name("(");
                for parameter in parameter_tokens(&tokens[declaration.open + 1..declaration.close]) {
                    context.parameter(&parameter, None);
                }
                context.add_to_long_name(" )");
                function_indents.push(declaration.indent);
            } else {
                pending = Some(declaration);
            }
        }

        index += 1;
    }
    while function_indents.pop().is_some() {
        context.pop_nesting();
    }
    Ok(())
}

fn python_declaration(
    tokens: &[Token],
    def_index: usize,
    indent: usize,
    start_line: i64,
) -> Option<PendingFunction> {
    let name_index = next_code(tokens, def_index + 1)?;
    if !is_code(&tokens[name_index]) || tokens[name_index].text == "(" {
        return None;
    }
    let open = next_code(tokens, name_index + 1)?;
    if tokens[open].text != "(" {
        return None;
    }
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let colon = next_code(tokens, close + 1)?;
    if tokens[colon].text != ":" {
        return None;
    }
    Some(PendingFunction {
        name_index,
        open,
        close,
        colon,
        start_line,
        indent,
    })
}

fn whitespace_width(text: &str) -> usize {
    text.chars()
        .map(|character| if character == '\t' { 8 } else { 1 })
        .sum()
}
