#[path = "js/bindings.rs"]
mod bindings;
#[path = "js/expression.rs"]
mod expression;
#[path = "js/signatures.rs"]
mod signatures;
#[path = "js/statements.rs"]
mod statements;
#[path = "js/states.rs"]
mod states;
#[path = "js/type_annotation.rs"]
mod type_annotation;

use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_javascript, tokenize_tsx, Token};

use expression::JsToken;
use signatures::{
    arrow_type_parameter_bounds, constructor_has_function_type, is_arrow_parameter_group,
    is_generator_method, is_grouped_property_value, return_type_colon,
};
use statements::ImpliedSemicolons;
use states::TsMachine;
use type_annotation::{
    followed_by_new_statement, packed_type_arguments, TypeAliasContext, TypeArguments,
};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["js", "cjs", "mjs"],
    language_names: &["javascript", "js"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "??", "case", "?"],
    tokenize: tokenize_javascript,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub static TYPESCRIPT_SPEC: ReaderSpec = ReaderSpec {
    extensions: &["ts"],
    language_names: &["typescript", "ts"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "??", "case", "?"],
    tokenize: tokenize_javascript,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

pub static TSX_SPEC: ReaderSpec = ReaderSpec {
    extensions: &["tsx", "jsx"],
    language_names: &["tsx", "jsx"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "??", "case", "?"],
    tokenize: tokenize_tsx,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

fn is_structure_keyword(text: &str) -> bool {
    matches!(
        text,
        "else"
            | "do"
            | "switch"
            | "try"
            | "finally"
            | "break"
            | "continue"
            | "with"
            | "if"
            | "elseif"
            | "for"
            | "while"
            | "catch"
            | "case"
            | "new"
    )
}

fn is_name_keyword(text: &str) -> bool {
    // Everything in structure_keywords except reserved_operators ('new'), plus 'function'.
    matches!(
        text,
        "else"
            | "do"
            | "switch"
            | "try"
            | "finally"
            | "break"
            | "continue"
            | "with"
            | "if"
            | "elseif"
            | "for"
            | "while"
            | "catch"
            | "case"
            | "function"
    )
}

fn is_marked_punctuation(text: &str) -> bool {
    matches!(text, "?" | ":" | "." | "?.")
}

fn is_special_token(text: &str) -> bool {
    is_marked_punctuation(text)
        || is_name_keyword(text)
        || matches!(text, "(" | "type" | "export")
}

fn ends_a_number(token: &str) -> bool {
    token.chars().next().is_some_and(|c| c.is_ascii_digit())
        && token.chars().all(|c| c.is_ascii_digit() || c == '_')
}

fn mapped_type_modifier(tokens: &[JsToken]) -> bool {
    for tok in tokens {
        if !tok.is_whitespace() && !tok.is_comment() {
            return matches!(tok.text.as_str(), ":" | ";" | "}");
        }
    }
    false
}

fn has_class_field_annotations(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".ts") || lower.ends_with(".tsx")
}

fn emit_token(
    tok: &JsToken,
    machine: &mut TsMachine,
    implied: &mut ImpliedSemicolons,
    context: &mut AnalysisContext,
) {
    let out = tok.to_token();
    if out.is_whitespace() || out.is_newline() || out.is_comment() {
        let _ = context.process_token_ref(&out);
        return;
    }
    if context.record_tokens {
        let tok_line = context.current_line + out.newline_count();
        if implied.step(tok, tok_line, &mut machine.signals) {
            context.record_implied_semicolon();
        }
    }
    let was_newline = context.newline;
    if context.process_token_ref(&out).is_some() {
        let saved_newline = context.newline;
        context.newline = was_newline;
        machine.step(tok, context);
        context.newline = saved_newline;
        if machine.just_ended_formals {
            context.mark_formal_end();
        }
    }
}

fn apply_type_member_name(machine: &TsMachine, mut tok: JsToken) -> JsToken {
    if machine.class_field_annotations && machine.type_literal_context() {
        tok.flags.member_name = true;
    }
    tok
}

fn read_type_arguments(
    arguments: Option<TypeArguments>,
    tok: &JsToken,
    machine: &TsMachine,
) -> (Option<TypeArguments>, bool, bool) {
    if let Some(mut args) = arguments {
        let simple = args.simple;
        let (keep, closed) = args.step(tok);
        let next = keep.then_some(args);
        return (next, closed, simple);
    }
    if tok.text == "<" {
        let next = machine.type_argument_context().then(TypeArguments::new);
        return (next, false, false);
    }
    let packed_closed =
        packed_type_arguments(&tok.text, tok.flags.jsx_markup) && machine.type_argument_context();
    (None, packed_closed, true)
}

/// Exact port of Python `TypeScriptReader.preprocess` + `TypeScriptStates` execution.
pub fn analyze(
    filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let class_field_annotations = has_class_field_annotations(filename);
    let mut machine = TsMachine::new(class_field_annotations);
    let mut implied = ImpliedSemicolons::new();

    let js_tokens: Vec<JsToken> = tokens.iter().map(JsToken::from_token).collect();
    let len = js_tokens.len();

    let mut line_start = false;
    let mut member_access = false;
    let mut before_dot = String::new();
    let mut keyword: Option<JsToken> = None;
    let mut type_alias: Option<TypeAliasContext> = None;
    let mut type_arguments: Option<TypeArguments> = None;

    let mut index = 0_usize;
    while index < len {
        let mut tok = js_tokens[index].clone();
        index += 1;

        if let Some(alias) = type_alias.as_mut() {
            if alias.step(&tok) {
                type_alias = None;
            }
        }

        if !tok.is_whitespace() {
            if let Some(mut kw) = keyword.take() {
                let first = tok.text.chars().next();
                if matches!(tok.text.as_str(), ":" | "=")
                    || (matches!(first, Some('(' | '<'))
                        && machine.member_name_context(Some(&tok.text)))
                {
                    kw.flags.member_name = true;
                }
                let kw = apply_type_member_name(&machine, kw);
                emit_token(&kw, &mut machine, &mut implied, context);
            }

            if tok.text == "new" && machine.last_token_text() == Some("*") {
                if machine.active_as_class() {
                    line_start = false;
                    if is_generator_method(&js_tokens[index..], machine.active_ternary_depth()) {
                        tok.flags.member_name = true;
                    }
                    emit_token(&tok, &mut machine, &mut implied, context);
                    continue;
                }
            }

            if line_start && !tok.is_comment() {
                line_start = false;
                machine.end_before_line_token(&tok, context);
            }

            if machine.has_ended_signatures() && !tok.is_comment() {
                if tok.text == "?" && class_field_annotations && machine.pending_async_parameter() {
                    machine.pop_ended_signature_only();
                    member_access = false;
                    let follower = js_tokens[index..]
                        .iter()
                        .find(|item| !item.is_whitespace() && !item.is_comment())
                        .map(|item| item.text.as_str());
                    if matches!(follower, Some(":" | "," | ")")) {
                        tok.flags.optional = true;
                    } else {
                        machine.begin_grouped_async_expression_on_active(context);
                    }
                    emit_token(&tok, &mut machine, &mut implied, context);
                    continue;
                }
                machine.end_signature_before_pop(&tok, context);
            }

            if type_arguments.is_none()
                && !member_access
                && !is_special_token(&tok.text)
                && !tok.text.starts_with('<')
            {
                emit_token(&tok, &mut machine, &mut implied, context);
                continue;
            }

            if type_alias.as_ref().is_some_and(|a| a.in_body) {
                type_arguments = None;
            } else if class_field_annotations {
                if tok.text == "type" && type_alias.is_none() {
                    type_alias = Some(TypeAliasContext::new());
                }
                if type_arguments.is_some() || tok.text.starts_with('<') {
                    let (next_args, closes, simple) =
                        read_type_arguments(type_arguments.take(), &tok, &machine);
                    type_arguments = next_args;
                    if closes {
                        line_start = followed_by_new_statement(&js_tokens[index..], simple);
                        member_access = false;
                        if line_start {
                            tok.flags.type_arg_end = true;
                        }
                        emit_token(&tok, &mut machine, &mut implied, context);
                        continue;
                    }
                }
            }

            if member_access && is_structure_keyword(&tok.text) {
                tok.flags.member_name = true;
                member_access = false;
            } else if is_marked_punctuation(&tok.text) {
                if tok.text == ":" {
                    let (is_cond, ends_arrow) = machine.conditional_colon();
                    if is_cond {
                        tok.flags.conditional_colon = true;
                        tok.flags.ends_arrow_body = ends_arrow;
                    }
                }
                member_access = matches!(tok.text.as_str(), "." | "?.");
                if tok.text == "?" && class_field_annotations {
                    if machine.optional_member_context() || machine.return_type_question() {
                        tok.flags.optional = true;
                    } else if matches!(machine.last_token_text(), Some("]" | "+" | "-")) {
                        if mapped_type_modifier(&js_tokens[index..]) {
                            tok.flags.mapped_question = true;
                            tok.flags.optional = true;
                            tok.flags.member_name = true;
                        }
                        emit_token(&tok, &mut machine, &mut implied, context);
                        continue;
                    }
                } else if tok.text == ":" && machine.last_token_text() == Some(")") {
                    if let Some((depth, unambiguous)) = machine.return_annotation_context() {
                        if unambiguous {
                            tok.flags.return_type_colon = true;
                        } else {
                            if return_type_colon(&js_tokens[index..], depth) {
                                tok.flags.return_type_colon = true;
                            }
                            emit_token(&tok, &mut machine, &mut implied, context);
                            continue;
                        }
                    }
                } else if member_access {
                    before_dot = if tok.text == "." {
                        machine.last_token_text().unwrap_or("").to_owned()
                    } else {
                        String::new()
                    };
                }
            } else if tok.text == "<"
                && class_field_annotations
                && machine.active_prev_token() == "new"
            {
                if constructor_has_function_type(&js_tokens[index..]) {
                    tok.flags.constructor_type_open = true;
                }
                emit_token(&tok, &mut machine, &mut implied, context);
                continue;
            } else if tok.text == "<"
                && machine.last_token_text() == Some("async")
                && class_field_annotations
            {
                if let Some(ternary_depth) = machine.generic_async_arrow_ternary() {
                    if let Some((_, formal_open)) =
                        arrow_type_parameter_bounds(&js_tokens[index..], ternary_depth, false)
                    {
                        tok.flags.arrow_type_param = true;
                        tok.flags.member_name = true;
                        emit_token(&tok, &mut machine, &mut implied, context);
                        for offset in 0..formal_open {
                            let mut item = js_tokens[index + offset].clone();
                            if item.is_newline() || item.is_comment() {
                                emit_token(&item, &mut machine, &mut implied, context);
                            } else if !item.is_whitespace() {
                                item.flags.arrow_type_param = true;
                                item.flags.member_name = true;
                                emit_token(&item, &mut machine, &mut implied, context);
                            }
                        }
                        let mut open_tok = js_tokens[index + formal_open].clone();
                        open_tok.flags.arrow_param_open = true;
                        emit_token(&open_tok, &mut machine, &mut implied, context);
                        index += formal_open + 1;
                        continue;
                    }
                }
                emit_token(&tok, &mut machine, &mut implied, context);
                continue;
            } else if tok.text == "("
                && matches!(
                    machine.last_token_text(),
                    Some(":" | "=" | "async" | ">")
                )
            {
                let previous = machine.last_token_text().unwrap_or("").to_owned();
                let property_ternary = if matches!(previous.as_str(), ":" | "async") {
                    machine.pending_property_arrow_ternary()
                } else {
                    None
                };
                let arrow_ternary = property_ternary.or_else(|| {
                    if previous != ":" {
                        machine.parameter_initializer_arrow_ternary(&previous)
                    } else {
                        None
                    }
                });
                if let Some(ternary_depth) = arrow_ternary {
                    if previous == ":" {
                        if is_grouped_property_value(&js_tokens[index..]) {
                            machine.clear_active_property_function_name();
                        }
                    } else if is_arrow_parameter_group(
                        &js_tokens[index..],
                        class_field_annotations,
                        ternary_depth,
                    ) {
                        tok.flags.arrow_param_open = true;
                    } else if property_ternary.is_some() {
                        machine.clear_active_property_function_name();
                    }
                    emit_token(&tok, &mut machine, &mut implied, context);
                    continue;
                }
            } else {
                if member_access && !tok.is_comment() {
                    member_access = false;
                }
                if is_name_keyword(&tok.text) {
                    keyword = Some(tok);
                    continue;
                }
            }

            if tok.text == "<"
                && class_field_annotations
                && matches!(
                    machine.last_token_text(),
                    None | Some("(" | "[" | "," | "=" | "async" | "return" | "default" | "?" | ":")
                )
            {
                let init_ternary = if machine.last_token_text() == Some("=") {
                    machine.parameter_initializer_arrow_ternary("=")
                } else {
                    None
                };
                if init_ternary.is_some() || machine.active_is_global() {
                    let ternary_depth = init_ternary.unwrap_or_else(|| machine.active_ternary_depth());
                    if let Some((type_close, formal_open)) =
                        arrow_type_parameter_bounds(&js_tokens[index..], ternary_depth, true)
                    {
                        tok.flags.arrow_type_param = true;
                        tok.flags.member_name = true;
                        emit_token(&tok, &mut machine, &mut implied, context);
                        for offset in 0..formal_open {
                            let mut item = js_tokens[index + offset].clone();
                            if item.is_newline() || item.is_comment() {
                                emit_token(&item, &mut machine, &mut implied, context);
                            } else if !item.is_whitespace() {
                                if offset < type_close {
                                    item.flags.arrow_type_param = true;
                                    item.flags.member_name = true;
                                }
                                emit_token(&item, &mut machine, &mut implied, context);
                            }
                        }
                        if init_ternary.is_some() {
                            let mut open_tok = js_tokens[index + formal_open].clone();
                            open_tok.flags.arrow_param_open = true;
                            emit_token(&open_tok, &mut machine, &mut implied, context);
                            index += formal_open + 1;
                        } else {
                            index += formal_open;
                        }
                        continue;
                    }
                }
            }

            emit_token(&tok, &mut machine, &mut implied, context);
        } else if tok.is_newline() {
            if let Some(kw) = keyword.take() {
                let kw = apply_type_member_name(&machine, kw);
                emit_token(&kw, &mut machine, &mut implied, context);
            }
            if member_access && ends_a_number(&before_dot) {
                member_access = false;
            }
            if machine.has_expression_arrows() || machine.awaiting_function_body() {
                line_start = true;
            }
            emit_token(&tok, &mut machine, &mut implied, context);
        }
    }

    if let Some(kw) = keyword.take() {
        let kw = apply_type_member_name(&machine, kw);
        emit_token(&kw, &mut machine, &mut implied, context);
    }

    machine.finish(context);
    Ok(())
}
