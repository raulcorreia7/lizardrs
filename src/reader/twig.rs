use super::common::{is_code, matching_delimiter, next_code, previous_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["twig"],
    language_names: &["twig"],
    conditions: &["if", "elseif", "else", "for", "and", "or", "?"],
    tokenize,
    analyze,
};

struct PendingFunction {
    name: String,
    name_index: usize,
    parameters: Vec<String>,
    kind: &'static str,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingFunction> = None;
    let mut ending_unit = None;
    let mut units = Vec::new();
    let mut template_has_code = false;
    let mut first_token = true;

    context.start_function_unqualified("(template)");
    context.current_function.nloc = 0;
    context.current_function.token_count = 0;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        let tag_name = is_tag_name(&tokens, index);
        if token.text == "{{" && units.is_empty() {
            template_has_code = true;
        }
        if token.text == "{%" {
            if let Some(tag) = next_code(&tokens, index + 1) {
                if units.is_empty() && is_template_code_tag(&tokens[tag].text) {
                    template_has_code = true;
                }
            }
        }
        if tag_name && matches!(token.text.as_str(), "macro" | "block") {
            if let Some(name_index) = next_code(&tokens, index + 1) {
                if is_code(&tokens[name_index]) {
                    let open = next_code(&tokens, name_index + 1);
                    let parameters = if open.is_some_and(|open| tokens[open].text == "(") {
                        let open = open.expect("Twig parameter open");
                        let close = matching_delimiter(&tokens, open, "(", ")");
                        close.map(|close| {
                            tokens[open + 1..close]
                                .iter()
                                .filter(|token| is_code(token))
                                .map(|token| token.text.clone())
                                .collect()
                        })
                        .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    pending = Some(PendingFunction {
                        name: tokens[name_index].text.clone(),
                        name_index,
                        parameters,
                        kind: if token.text == "macro" { "macro" } else { "block" },
                    });
                }
            }
        }
        if tag_name && matches!(token.text.as_str(), "endmacro" | "endblock") {
            let kind = if token.text == "endmacro" { "macro" } else { "block" };
            if units.last().copied() == Some(kind) {
                ending_unit = Some(kind);
            }
        }

        let processed = context.process_token(token.clone());
        let actual_line = context.current_line;
        if first_token {
            context.current_function.start_line = actual_line - token.newline_count();
            first_token = false;
        }
        if pending.as_ref().is_some_and(|function| function.name_index == index) {
            let function = pending.take().expect("pending Twig function");
            units.push(function.kind);
            context.start_function_unqualified(&function.name);
            for parameter in function.parameters {
                context.parameter(&parameter, None);
            }
        }

        if let Some(processed) = processed {
            if processed.text == ";" {
                if let Some(kind) = ending_unit.take() {
                    if units.last().copied() == Some(kind) {
                        units.pop();
                        context.pop_nesting();
                    }
                }
            }
        }
    }
    while units.pop().is_some() {
        context.pop_nesting();
    }
    if !template_has_code {
        context.forgive = true;
    }
    context.end_of_function();
    Ok(())
}

fn is_tag_name(tokens: &[Token], index: usize) -> bool {
    previous_code(tokens, index)
        .is_some_and(|previous| tokens[previous].text == "{%")
}

fn is_template_code_tag(tag: &str) -> bool {
    matches!(
        tag,
        "apply" | "autoescape" | "cache" | "deprecated" | "do" | "embed" | "flush"
            | "for" | "guard" | "if" | "include" | "sandbox" | "set" | "types"
            | "verbatim" | "with" | "raw" | "spaceless" | "filter"
    )
}

fn tokenize(source: &str) -> Vec<Token> {
    let mut result = Vec::new();
    let mut position = 0;
    while position < source.len() {
        let output = source[position..].find("{{");
        let statement = source[position..].find("{%");
        let (start, kind) = match (output, statement) {
            (Some(output), Some(statement)) if output < statement => (position + output, "output"),
            (Some(_), Some(statement)) => (position + statement, "statement"),
            (Some(output), None) => (position + output, "output"),
            (None, Some(statement)) => (position + statement, "statement"),
            (None, None) => {
                emit_text(&source[position..], &mut result);
                break;
            }
        };
        emit_text(&source[position..start], &mut result);
        let (open, close) = if kind == "output" { ("{{", "}}") } else { ("{%", "%}") };
        let content_start = start + open.len();
        let Some(relative_end) = source[content_start..].find(close) else {
            emit_text(&source[start..], &mut result);
            break;
        };
        let content_end = content_start + relative_end;
        result.push(Token::new(open));
        result.extend(tokenize_c_like(&source[content_start..content_end]));
        result.push(Token::new(";"));
        position = content_end + close.len();
    }
    result
}

fn emit_text(text: &str, result: &mut Vec<Token>) {
    for raw in text.split_inclusive('\n') {
        let (content, ending) = if let Some(content) = raw.strip_suffix("\r\n") {
            (content, "\r\n")
        } else if let Some(content) = raw.strip_suffix('\n') {
            (content, "\n")
        } else if let Some(content) = raw.strip_suffix('\r') {
            (content, "\r")
        } else {
            (raw, "")
        };
        let trimmed = content.trim();
        if !trimmed.is_empty() {
            result.push(Token::new(format!("\"{trimmed}\"")));
        }
        if !ending.is_empty() {
            result.extend(tokenize_c_like(ending));
        }
    }
}
