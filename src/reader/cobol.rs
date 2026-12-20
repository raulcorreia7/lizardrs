use super::common::{is_code, next_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["cbl", "cob", "cobol"],
    language_names: &["cobol"],
    conditions: &[
        "IF", "ELSE IF", "ELSEIF", "UNTIL", "TIMES", "VARYING", "AT END", "AND", "OR", "WHEN",
    ],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut awaiting_paragraph = false;
    let mut pending_name: Option<(usize, String, i64)> = None;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        if token.text == "@COBOL_PARAGRAPH" {
            if context.current_function.name != "*global*" {
                context.pop_nesting();
            }
            awaiting_paragraph = true;
        } else if awaiting_paragraph && is_code(&token) && !token.text.trim().is_empty() {
            pending_name = Some((index, token.text.clone(), context.current_line));
            awaiting_paragraph = false;
        }

        let processed = context.process_token(token);
        let actual_line = context.current_line;
        if pending_name.as_ref().is_some_and(|(name_index, _, _)| *name_index == index) {
            let (_, name, start_line) = pending_name.take().expect("pending COBOL paragraph");
            context.current_line = start_line;
            context.start_function(&name);
            context.current_line = actual_line;
        }
        let _ = processed;
    }
    if context.current_function.name != "*global*" {
        context.end_of_function();
    }
    Ok(())
}

fn tokenize(source: &str) -> Vec<Token> {
    let mut result = Vec::new();
    let mut in_procedure = false;
    for raw_line in source.split_inclusive('\n') {
        let (body, ending, comment) = fixed_line(raw_line);
        if comment {
            let mut token = Token::new(format!("*>{body}"));
            token.kind = TokenKind::Comment;
            result.push(token);
            result.extend(tokenize_c_like(ending));
            continue;
        }

        let mut line_tokens = merge_hyphens(tokenize_c_like(&format!("{body}{ending}")));
        if in_procedure && is_paragraph_header(&line_tokens) {
            let first = line_tokens
                .iter()
                .position(|token| is_code(token) && !token.text.trim().is_empty())
                .expect("paragraph name");
            let period = next_code(&line_tokens, first + 1).expect("paragraph period");
            result.push(Token::new("@COBOL_PARAGRAPH"));
            result.push(line_tokens[first].clone());
            result.extend(
                line_tokens[period + 1..]
                    .iter()
                    .filter(|token| !token.is_whitespace() || token.is_newline())
                    .cloned(),
            );
        } else {
            result.append(&mut line_tokens);
        }
        if body.to_uppercase().contains("PROCEDURE DIVISION") {
            in_procedure = true;
        }
    }
    result
}

fn fixed_line(line: &str) -> (String, &str, bool) {
    let (content, ending) = line
        .strip_suffix("\r\n")
        .map(|content| (content, "\r\n"))
        .or_else(|| line.strip_suffix('\n').map(|content| (content, "\n")))
        .or_else(|| line.strip_suffix('\r').map(|content| (content, "\r")))
        .unwrap_or((line, ""));
    if content.len() < 7 {
        return (content.to_owned(), ending, false);
    }
    let indicator = content.as_bytes()[6] as char;
    let body = content[7..].to_owned();
    match indicator {
        '*' | '/' | 'D' | 'd' => (body, ending, true),
        _ => (body, ending, false),
    }
}

fn is_paragraph_header(tokens: &[Token]) -> bool {
    let Some(first) = tokens
        .iter()
        .position(|token| is_code(token) && !token.text.trim().is_empty())
    else {
        return false;
    };
    let Some(period) = next_code(tokens, first + 1) else {
        return false;
    };
    if tokens[period].text != "." {
        return false;
    }
    let leading = tokens[..first]
        .iter()
        .map(|token| if token.is_whitespace() { token.text.len() } else { 0 })
        .sum::<usize>();
    let name = &tokens[first].text;
    leading < 4
        && name.chars().next().is_some_and(|character| character.is_alphanumeric())
        && !matches!(
            name.to_uppercase().as_str(),
            "IDENTIFICATION"
                | "PROGRAM-ID"
                | "PROCEDURE"
                | "ENVIRONMENT"
                | "DATA"
                | "WORKING-STORAGE"
                | "FILE"
                | "LINKAGE"
        )
}

fn merge_hyphens(tokens: Vec<Token>) -> Vec<Token> {
    let mut result = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        if index + 2 < tokens.len()
            && is_word(&tokens[index].text)
            && tokens[index + 1].text == "-"
            && is_word(&tokens[index + 2].text)
        {
            let mut token = tokens[index].clone();
            token.text.push('-');
            token.text.push_str(&tokens[index + 2].text);
            result.push(token);
            index += 3;
        } else {
            let mut token = tokens[index].clone();
            let upper = token.text.to_uppercase();
            if token.is_code()
                && matches!(
                    upper.as_str(),
                    "IF" | "ELSE" | "UNTIL" | "TIMES" | "VARYING" | "AT" | "AND" | "OR" | "WHEN"
                )
            {
                token.text = upper;
            }
            result.push(token);
            index += 1;
        }
    }
    result
}

fn is_word(token: &str) -> bool {
    !token.is_empty()
        && token
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_')
}
