use crate::domain::context::{AnalysisContext, Nesting};
use crate::domain::lang::ReaderSpec;
use crate::domain::lang::common::{is_code, matching_delimiter, next_code, previous_code};
use crate::lex::buf::TokenBuf;
use crate::lex::{Token, tokenize_ruby};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["rb"],
    language_names: &["ruby"],
    conditions: &[
        "if", "unless", "elsif", "elseif", "while", "until", "for", "when", "ensure", "&&", "||",
        "and", "or", "rescue", "?",
    ],
    tokenize: tokenize_ruby,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

struct PendingMethod {
    name: String,
    name_index: usize,
    parameters: Vec<String>,
    has_parentheses: bool,
    endless_equals: Option<usize>,
}

struct EndlessMethod {
    equals_index: usize,
    nesting_len: usize,
    body_started: bool,
    brackets: usize,
    value_complete: bool,
}

#[derive(Clone, Copy)]
enum RSpecState {
    Idle,
    AwaitDescription,
    Example(usize),
}

/// Zero-per-token-`String`-allocation direct Ruby analyzer over worker-reusable `TokenBuf`.
pub fn analyze_direct(
    _filename: &str,
    source: &str,
    buf: &mut TokenBuf,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    crate::lex::ruby_buf::tokenize_ruby_into_buf(source, buf);
    super::ruby_machine::analyze(source, buf, context)
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingMethod> = None;
    let mut endless: Option<EndlessMethod> = None;
    let mut rspec_state = RSpecState::Idle;
    let mut last_code: Option<usize> = None;

    for index in 0..tokens.len() {
        let token = &tokens[index];
        if token.text == "def" {
            pending = ruby_method(&tokens, index, context.current_line);
        }

        let starts_line = context.newline
            || previous_code(&tokens, index).is_some_and(|previous| tokens[previous].text == ";");
        let token_starts_line = context.newline;
        let processed = context.process_token_ref(token);
        let became_function_name = processed.is_some()
            && pending
                .as_ref()
                .is_some_and(|method| method.name_index == index);
        if became_function_name {
            let method = pending.take().expect("pending Ruby method");
            let endless_equals = method.endless_equals;
            context.start_function_unqualified(&method.name);
            if method.has_parentheses {
                for parameter in method.parameters {
                    context.parameter(&parameter, None);
                }
                context.add_to_long_name(" )");
            }
            if let Some(equals_index) = endless_equals {
                endless = Some(EndlessMethod {
                    equals_index,
                    nesting_len: context.nesting_stack.len(),
                    body_started: false,
                    brackets: 0,
                    value_complete: false,
                });
            }
        }

        if !became_function_name && let Some(state) = endless.as_mut() {
            if index == state.equals_index {
                state.body_started = false;
                state.value_complete = false;
            } else if index > state.equals_index
                && processed.is_some()
                && token.is_code()
                && !token.text.trim().is_empty()
            {
                state.body_started = true;
                match token.text.as_str() {
                    "(" | "[" => state.brackets += 1,
                    ")" | "]" => state.brackets = state.brackets.saturating_sub(1),
                    _ => {}
                }
                state.value_complete = ruby_ends_value(token);
            }
        }

        let mut skip_structure = became_function_name;
        if !became_function_name {
            match rspec_state {
                RSpecState::AwaitDescription => {
                    if token.is_code() {
                        if rspec_description_start(token)
                            && !(token_starts_line && !token.text.contains('\n'))
                        {
                            if matches!(token.text.as_str(), "do" | "{") {
                                let name =
                                    last_code.map(|i| tokens[i].text.as_str()).unwrap_or("it");
                                context.start_function_unqualified(name);
                                rspec_state = RSpecState::Idle;
                                skip_structure = true;
                            } else {
                                rspec_state = RSpecState::Example(0);
                            }
                        } else {
                            rspec_state = RSpecState::Idle;
                        }
                    }
                }
                RSpecState::Example(braces) => {
                    if matches!(token.text.as_str(), "do" | "{") {
                        let name = last_code.map(|i| tokens[i].text.as_str()).unwrap_or("it");
                        context.start_function_unqualified(name);
                        rspec_state = RSpecState::Idle;
                        skip_structure = true;
                    } else if token.text == "${" {
                        rspec_state = RSpecState::Example(braces + 1);
                        skip_structure = true;
                    } else if token.text == "}" {
                        if braces > 0 {
                            rspec_state = RSpecState::Example(braces - 1);
                            skip_structure = true;
                        } else {
                            rspec_state = RSpecState::Idle;
                        }
                    } else {
                        skip_structure = true;
                    }
                }
                RSpecState::Idle => {
                    let block_start =
                        last_code.is_some_and(|i| matches!(tokens[i].text.as_str(), "{" | "do"));
                    if token.text == "it"
                        && !token.member_name
                        && (starts_line || last_code.is_none() || block_start)
                    {
                        rspec_state = RSpecState::AwaitDescription;
                    }
                }
            }
        }
        if let Some(processed) = processed
            && !processed.member_name
            && !skip_structure
        {
            match processed.text.as_str() {
                "if" | "unless" | "while" | "until" | "for" | "case" | "begin" | "class"
                | "module" => {
                    let opens_block = match processed.text.as_str() {
                        "if" | "unless" | "while" | "until" | "for" => {
                            !ruby_follows_value(&tokens, index, starts_line)
                        }
                        _ => true,
                    };
                    let loop_do = matches!(processed.text.as_str(), "while" | "until" | "for")
                        && ruby_loop_do_ahead(&tokens, index);
                    if opens_block && !loop_do {
                        context.add_bare_nesting();
                    }
                }
                "do" => context.add_bare_nesting(),
                "end" | "}" => context.pop_nesting(),
                "{" | "${" => context.add_bare_nesting(),
                _ => {}
            }
        }
        if endless
            .as_ref()
            .is_some_and(|state| context.nesting_stack.len() < state.nesting_len)
        {
            endless = None;
        }
        if token.is_newline() && !context.generated_code {
            let finish = endless.as_ref().is_some_and(|state| {
                state.body_started
                    && state.value_complete
                    && state.brackets == 0
                    && context.nesting_stack.len() == state.nesting_len
                    && matches!(context.nesting_stack.last(), Some(Nesting::Function(_)))
                    && next_code(&tokens, index + 1)
                        .is_none_or(|next| !matches!(tokens[next].text.as_str(), "." | "&"))
            });
            if finish {
                context.pop_nesting();
                endless = None;
            }
        }
        if token.is_code() && !token.text.trim().is_empty() {
            last_code = Some(index);
        }
    }
    if let Some(state) = endless.take()
        && !context.generated_code
        && state.body_started
        && state.value_complete
        && state.brackets == 0
        && context.nesting_stack.len() == state.nesting_len
        && matches!(context.nesting_stack.last(), Some(Nesting::Function(_)))
    {
        context.pop_nesting();
    }
    Ok(())
}

fn ruby_follows_value(tokens: &[Token], index: usize, starts_line: bool) -> bool {
    !starts_line
        && previous_code(tokens, index).is_some_and(|previous| ruby_ends_value(&tokens[previous]))
}

fn ruby_loop_do_ahead(tokens: &[Token], index: usize) -> bool {
    let mut depth = 0_usize;
    for token in &tokens[index + 1..] {
        if token.is_newline() || token.newline_count() > 0 {
            if depth == 0 {
                return false;
            }
            continue;
        }
        if !is_code(token) || token.text.trim().is_empty() {
            continue;
        }
        match token.text.as_str() {
            "(" | "[" | "{" | "${" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            "do" if depth == 0 && !token.member_name => return true,
            ";" if depth == 0 => return false,
            _ => {}
        }
    }
    false
}

fn ruby_ends_value(token: &Token) -> bool {
    if token.member_name {
        return true;
    }
    if matches!(
        token.text.as_str(),
        "and"
            | "or"
            | "not"
            | "then"
            | "else"
            | "elsif"
            | "do"
            | "begin"
            | "ensure"
            | "case"
            | "when"
            | "in"
            | "if"
            | "unless"
            | "while"
            | "until"
            | "for"
    ) {
        return false;
    }
    let Some(end) = token.text.chars().last() else {
        return false;
    };
    end.is_alphanumeric()
        || matches!(end, '_' | ')' | ']' | '}' | '"' | '\'' | '`')
        || (token.text.chars().count() > 1
            && (matches!(end, '?' | '!' | '/') || matches!(token.text.as_str(), ":*" | ":**")))
        || (token.text.starts_with('%') && token.text.chars().count() > 2)
}

fn rspec_description_start(token: &Token) -> bool {
    if !token.is_code() {
        return false;
    }
    matches!(token.text.as_str(), "do" | "{" | "(")
        || token.text.starts_with('"')
        || token.text.starts_with('\'')
        || token.text.starts_with(':')
        || (token.text.starts_with('%') && token.text.len() > 2)
}

fn ruby_method(tokens: &[Token], keyword: usize, _start_line: i64) -> Option<PendingMethod> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) {
        return None;
    }
    let mut name = tokens[name_index].text.clone();
    let mut last_name_index = name_index;
    if tokens[name_index].text != "[" {
        while let Some(dot) = next_code(tokens, last_name_index + 1) {
            if tokens[dot].text != "." {
                break;
            }
            let Some(part) = next_code(tokens, dot + 1) else {
                break;
            };
            name.push('.');
            name.push_str(&tokens[part].text);
            last_name_index = part;
        }
    }
    let after_name = next_code(tokens, last_name_index + 1);
    let (parameters, has_parentheses, parameters_end) = if after_name.is_some_and(|index| {
        tokens[index].text == "(" && ruby_parameters_on_same_line(tokens, last_name_index, index)
    }) {
        let open = after_name.expect("Ruby parameter open");
        let close = matching_delimiter(tokens, open, "(", ")")?;
        (
            tokens[open + 1..close]
                .iter()
                .filter(|token| is_code(token))
                .map(|token| token.text.clone())
                .collect(),
            true,
            Some(close),
        )
    } else {
        (Vec::new(), false, None)
    };
    let endless_equals = ruby_endless_equals(
        tokens,
        keyword,
        last_name_index,
        parameters_end.unwrap_or(last_name_index),
    );
    Some(PendingMethod {
        name,
        name_index,
        parameters,
        has_parentheses,
        endless_equals,
    })
}

fn ruby_endless_equals(
    tokens: &[Token],
    keyword: usize,
    last_name_index: usize,
    search_start: usize,
) -> Option<usize> {
    if tokens[keyword + 1..=last_name_index]
        .iter()
        .any(|token| token.is_newline() || token.newline_count() > 0 || token.text == ";")
    {
        return None;
    }
    for index in search_start + 1..tokens.len() {
        if tokens[index].is_newline()
            || tokens[index].newline_count() > 0
            || tokens[index].text == ";"
        {
            break;
        }
        if !is_code(&tokens[index]) || tokens[index].text.trim().is_empty() {
            continue;
        }
        if tokens[index].text == "=" {
            let previous = previous_code(tokens, index);
            if previous.is_some_and(|previous| tokens[previous].text == ")")
                || tokens[index].space_before
            {
                return Some(index);
            }
        }
        return None;
    }
    None
}

fn ruby_parameters_on_same_line(tokens: &[Token], name: usize, open: usize) -> bool {
    !tokens[name + 1..open]
        .iter()
        .any(|token| token.is_newline() || token.newline_count() > 0 || token.text == ";")
}
