use super::bindings::bracket_closer;
use super::expression::{
    ends_expression, is_python_identifier_or_dollar, starts_statement, JsToken,
};
use super::type_annotation::TypeAnnotationState;

fn is_sig_skip(tok: &JsToken) -> bool {
    tok.is_whitespace() || tok.is_comment() || tok.flags.jsx_markup
}

fn next_sig_token<'a>(tokens: &'a [JsToken], cursor: &mut usize) -> Option<&'a JsToken> {
    while *cursor < tokens.len() {
        let tok = &tokens[*cursor];
        *cursor += 1;
        if !is_sig_skip(tok) {
            return Some(tok);
        }
    }
    None
}

fn parenthesis_follower<'a>(
    first: Option<&'a JsToken>,
    tokens: &'a [JsToken],
    cursor: &mut usize,
) -> Option<&'a JsToken> {
    let first = first?;
    if first.text == ")" {
        return next_sig_token(tokens, cursor);
    }
    let mut depth: usize = 1 + usize::from(first.text == "(");
    while let Some(tok) = next_sig_token(tokens, cursor) {
        if tok.text == "(" {
            depth += 1;
        } else if tok.text == ")" {
            depth -= 1;
            if depth == 0 {
                return next_sig_token(tokens, cursor);
            }
        }
    }
    None
}

/// Exact port of `constructor_has_function_type`.
pub fn constructor_has_function_type(tokens: &[JsToken]) -> bool {
    let mut cursor = 0;
    let mut annotation = TypeAnnotationState::new(false, false, false, false);
    let mut has_arrow = false;
    let mut direct_arrow = false;
    while let Some(tok) = next_sig_token(tokens, &mut cursor) {
        if tok.text == "("
            && ends_expression(annotation.last_token.as_deref().unwrap_or(""), false)
        {
            return false;
        }
        if tok.text == "=>" {
            has_arrow = true;
            direct_arrow |= annotation.brackets.is_empty();
        }
        if annotation.step(tok, None) {
            if tok.text == "," {
                annotation = TypeAnnotationState::new(false, false, false, false);
            } else {
                let follower = next_sig_token(tokens, &mut cursor).map(|t| t.text.as_str());
                return tok.text == ">"
                    && has_arrow
                    && (direct_arrow
                        || matches!(
                            follower,
                            Some("(" | ";" | "," | ")" | "]" | "}") | None
                        ));
            }
        }
    }
    false
}

/// Exact port of `is_grouped_property_value`.
pub fn is_grouped_property_value(tokens: &[JsToken]) -> bool {
    let mut cursor = 0;
    let first = next_sig_token(tokens, &mut cursor);
    if matches!(
        first.map(|t| t.text.as_str()),
        Some("(" | "async" | "function")
    ) {
        return false;
    }
    !matches!(
        parenthesis_follower(first, tokens, &mut cursor).map(|t| t.text.as_str()),
        None | Some("=>" | ":")
    )
}

/// Exact port of `is_generator_method`.
pub fn is_generator_method(tokens: &[JsToken], ternary_depth: usize) -> bool {
    let mut cursor = 0;
    let opening = next_sig_token(tokens, &mut cursor);
    let Some(opening) = opening else {
        return false;
    };
    if opening.text != "(" {
        return opening.text.starts_with('<');
    }
    let first = next_sig_token(tokens, &mut cursor);
    let follower = parenthesis_follower(first, tokens, &mut cursor).map(|t| t.text.as_str());
    follower == Some("{") || (follower == Some(":") && ternary_depth == 0)
}

/// Exact port of `is_arrow_parameter_group`.
pub fn is_arrow_parameter_group(
    tokens: &[JsToken],
    has_annotations: bool,
    ternary_depth: usize,
) -> bool {
    let mut cursor = 0;
    let first = next_sig_token(tokens, &mut cursor);
    let follower = parenthesis_follower(first, tokens, &mut cursor).map(|t| t.text.as_str());
    follower == Some("=>")
        || (follower == Some(":")
            && has_annotations
            && (ternary_depth == 0 || return_type_colon(&tokens[cursor..], ternary_depth)))
}

/// Exact port of `arrow_type_parameter_bounds`.
/// Returns `(type_close_offset, formal_open_offset)` relative to `tokens`.
pub fn arrow_type_parameter_bounds(
    tokens: &[JsToken],
    ternary_depth: usize,
    require_type_syntax: bool,
) -> Option<(usize, usize)> {
    let mut cursor = 0;
    let next_type_tok = |cursor: &mut usize| -> Option<(usize, &JsToken)> {
        while *cursor < tokens.len() {
            let idx = *cursor;
            let tok = &tokens[idx];
            *cursor += 1;
            if tok.flags.jsx_markup {
                return None;
            }
            if !tok.is_whitespace() && !tok.is_comment() {
                return Some((idx, tok));
            }
        }
        None
    };

    let mut has_type_syntax = false;
    let close_offset;
    loop {
        let Some((mut offset, mut tok)) = next_type_tok(&mut cursor) else {
            return None;
        };
        if tok.text == ">" {
            close_offset = offset;
            break;
        }
        if tok.text == "const" {
            let Some((next_off, next_tok)) = next_type_tok(&mut cursor) else {
                return None;
            };
            offset = next_off;
            tok = next_tok;
        }
        if !is_python_identifier_or_dollar(&tok.text) {
            return None;
        }
        let Some((mut off2, mut tok2)) = next_type_tok(&mut cursor) else {
            return None;
        };
        has_type_syntax |= matches!(tok2.text.as_str(), "," | "extends" | "=");
        if tok2.text == "extends" {
            let (o, t) = type_parameter_annotation_end(tokens, &mut cursor)?;
            off2 = o;
            tok2 = t;
        }
        if tok2.text == "=" {
            let (o, t) = type_parameter_annotation_end(tokens, &mut cursor)?;
            off2 = o;
            tok2 = t;
        }
        if tok2.text == ">" {
            close_offset = off2;
            break;
        }
        if tok2.text != "," {
            let _ = offset;
            return None;
        }
    }

    if require_type_syntax && !has_type_syntax {
        return None;
    }
    let (formal_open, opening) = next_type_tok(&mut cursor)?;
    if opening.text == "(" && is_arrow_parameter_group(&tokens[cursor..], true, ternary_depth) {
        Some((close_offset, formal_open))
    } else {
        None
    }
}

fn type_parameter_annotation_end<'a>(
    tokens: &'a [JsToken],
    cursor: &mut usize,
) -> Option<(usize, &'a JsToken)> {
    let mut annotation = TypeAnnotationState::new(false, false, false, false);
    while *cursor < tokens.len() {
        let idx = *cursor;
        let tok = &tokens[idx];
        *cursor += 1;
        if tok.flags.jsx_markup {
            return None;
        }
        if tok.is_whitespace() || tok.is_comment() {
            continue;
        }
        if annotation.step(tok, None) {
            if annotation.conditional_questions > 0 {
                return None;
            }
            return Some((idx, tok));
        }
    }
    None
}

/// Exact port of `return_type_colon`.
pub fn return_type_colon(tokens: &[JsToken], depth: usize) -> bool {
    let mut annotation = TypeAnnotationState::new(false, false, false, false);
    for (idx, tok) in tokens.iter().enumerate() {
        if tok.is_whitespace() || tok.is_comment() {
            continue;
        }
        if annotation.step(tok, None) {
            let saved = annotation.saved_token.as_ref().map(|t| t.text.as_str());
            if saved != Some("=>") {
                return false;
            }
            return depth == 0 || has_branch_separators(&tokens[idx + 1..], depth);
        }
    }
    false
}

fn has_branch_separators(tokens: &[JsToken], mut required: usize) -> bool {
    let mut stack: Vec<&'static str> = Vec::new();
    let mut questions: usize = 0;
    let mut previous = "";
    let mut prev_type_arg_end = false;
    let mut line_start = false;
    for tok in tokens {
        if tok.is_whitespace() || tok.is_comment() {
            line_start |= tok.has_newline();
            continue;
        }
        let text = tok.text.as_str();
        if stack.is_empty() {
            if line_start && ends_expression(previous, prev_type_arg_end) && starts_statement(text) {
                return false;
            }
            if matches!(text, ";" | "," | ")" | "]" | "}") {
                return false;
            }
            if text == "?" {
                questions += 1;
            } else if text == ":" {
                if questions == 0 {
                    required -= 1;
                    if required == 0 {
                        return true;
                    }
                } else {
                    questions -= 1;
                }
            }
        }
        if let Some(closer) = bracket_closer(text) {
            stack.push(closer);
        } else if stack.last().copied() == Some(text) {
            stack.pop();
        }
        previous = text;
        prev_type_arg_end = tok.flags.type_arg_end;
        line_start = false;
    }
    false
}
