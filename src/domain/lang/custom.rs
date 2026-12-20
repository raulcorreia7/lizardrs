use crate::core::config::{CustomBlockStyle, CustomLanguageRule};
use crate::core::model::FileInfo;
use crate::domain::context::AnalysisContext;
use crate::lex::{Token, TokenizeOptions, tokenize_with_options};

/// Analyzes `code` using a declarative `CustomLanguageRule` defined in TOML or code.
pub fn analyze_custom_rule(rule: &CustomLanguageRule, filename: &str, code: &str) -> FileInfo {
    let options = TokenizeOptions {
        c_comments: rule.c_comments,
        hash_comments: rule.hash_comments,
        macros: false,
        ..TokenizeOptions::default()
    };
    let tokens = tokenize_with_options(code, options);
    let mut context = AnalysisContext::new(filename, &[], &[]);
    context.language_names = vec![rule.name.clone()];
    context.conditions_case_insensitive = rule.case_insensitive;
    for cond in &rule.conditions {
        context.conditions.insert(cond.clone());
    }
    match rule.block_style {
        CustomBlockStyle::Brace => {
            analyze_custom_brace(&rule.function_keyword, tokens, &mut context);
        }
        CustomBlockStyle::Indent => {
            analyze_custom_indent(&rule.function_keyword, tokens, &mut context);
        }
    }
    context.finish()
}

fn analyze_custom_brace(keyword: &str, tokens: Vec<Token>, context: &mut AnalysisContext) {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        Global,
        Name,
        Params(usize),
        WaitBody,
        Body(usize),
    }
    let mut state = State::Global;
    for token in tokens {
        if token.is_newline() || token.is_comment() {
            let _ = context.process_token_ref(&token);
            continue;
        }
        if token.is_whitespace() {
            continue;
        }
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        let t = processed.text.as_str();
        match state {
            State::Global => {
                if !keyword.is_empty() && t == keyword {
                    context.push_new_function("");
                    state = State::Name;
                }
            }
            State::Name => {
                if t == "(" {
                    context.add_to_function_name("(anonymous)");
                    state = State::Params(1);
                } else if t == "{" {
                    context.add_to_function_name("(anonymous)");
                    state = State::Body(1);
                } else {
                    context.add_to_function_name(t);
                    state = State::WaitBody;
                }
            }
            State::WaitBody => {
                if t == "(" {
                    state = State::Params(1);
                } else if t == "{" {
                    state = State::Body(1);
                } else if t == ";" {
                    context.end_of_function();
                    state = State::Global;
                }
            }
            State::Params(mut depth) => {
                if t == "(" {
                    depth += 1;
                } else if t == ")" {
                    depth -= 1;
                    if depth == 0 {
                        state = State::WaitBody;
                        continue;
                    }
                } else if depth == 1 {
                    context.parameter(t, None);
                }
                state = State::Params(depth);
            }
            State::Body(mut depth) => {
                if t == "{" {
                    depth += 1;
                } else if t == "}" {
                    depth -= 1;
                    if depth == 0 {
                        context.end_of_function();
                        state = State::Global;
                        continue;
                    }
                }
                state = State::Body(depth);
            }
        }
    }
    if matches!(state, State::Body(_)) {
        context.end_of_function();
    }
}

fn analyze_custom_indent(keyword: &str, tokens: Vec<Token>, context: &mut AnalysisContext) {
    let mut current_indent = 0_usize;
    let mut at_line_start = true;
    let mut open_indents: Vec<usize> = Vec::new();
    let mut awaiting_name = false;
    let mut in_params: Option<usize> = None;

    for token in tokens {
        if token.is_newline() {
            let _ = context.process_token_ref(&token);
            at_line_start = true;
            current_indent = 0;
            continue;
        }
        if token.is_whitespace() {
            if at_line_start {
                for ch in token.text.chars() {
                    current_indent += if ch == '\t' { 4 } else { 1 };
                }
            }
            continue;
        }
        if token.is_comment() {
            let _ = context.process_token_ref(&token);
            continue;
        }
        if at_line_start {
            at_line_start = false;
            while let Some(&fn_indent) = open_indents.last() {
                if current_indent <= fn_indent {
                    open_indents.pop();
                    context.end_of_function();
                } else {
                    break;
                }
            }
        }
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        let t = processed.text.as_str();
        if awaiting_name {
            awaiting_name = false;
            context.add_to_function_name(t);
            continue;
        }
        if let Some(mut depth) = in_params {
            if t == "(" {
                depth += 1;
            } else if t == ")" {
                depth -= 1;
                if depth == 0 {
                    in_params = None;
                    continue;
                }
            } else if depth == 1 {
                context.parameter(t, None);
            }
            in_params = Some(depth);
            continue;
        }
        if !keyword.is_empty() && t == keyword {
            context.push_new_function("");
            open_indents.push(current_indent);
            awaiting_name = true;
        } else if t == "(" && !open_indents.is_empty() && context.current_function.nloc == 1 {
            in_params = Some(1);
        }
    }
    while open_indents.pop().is_some() {
        context.end_of_function();
    }
}
