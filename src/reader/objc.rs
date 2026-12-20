use super::clike_rvalue;
use super::common::{
    code_token_count, is_code, matching_delimiter, next_code, parameter_tokens, previous_code,
};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_family, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["m", "mm"],
    language_names: &["objectivec", "objective-c", "objc"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "case", "?"],
    tokenize: tokenize_c_family,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
    analyze,
};

struct PendingDeclaration {
    name: String,
    open: usize,
    close: usize,
    start_index: usize,
    start_line: i64,
}

#[derive(Clone)]
enum MethodEvent {
    Name {
        index: usize,
        name: String,
        long_name: String,
    },
    LongName {
        index: usize,
        long_name: String,
    },
}

struct PendingMethod {
    selector_start: usize,
    body_open: usize,
    body_close: usize,
    events: Vec<MethodEvent>,
    start_line: i64,
}

struct ActiveMethod {
    body_open: usize,
    body_close: usize,
    events: Vec<MethodEvent>,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingDeclaration> = None;
    let mut pending_method: Option<PendingMethod> = None;
    let mut active_method: Option<ActiveMethod> = None;
    let mut rvalue = clike_rvalue::ReferenceClassifier::new(true, context.conditions.contains("&&"));
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ObjcSkip {
        None,
        Declaration,
        ProtocolHeader,
        ProtocolExpr,
    }
    let mut skip = ObjcSkip::None;
    let mut after_at = false;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        let starts_line = context.newline;
        let mut suppressed = skip != ObjcSkip::None;
        match skip {
            ObjcSkip::None => {
                if token.is_code() {
                    if after_at {
                        after_at = false;
                        if token.text == "interface" {
                            skip = ObjcSkip::Declaration;
                            suppressed = true;
                            pending = None;
                        } else if token.text == "protocol" {
                            skip = ObjcSkip::ProtocolHeader;
                            suppressed = true;
                            pending = None;
                        }
                    } else if token.text == "@" {
                        after_at = true;
                    }
                }
            }
            ObjcSkip::Declaration => {
                if token.is_code() {
                    if after_at {
                        after_at = false;
                        if token.text == "end" {
                            skip = ObjcSkip::None;
                        }
                    } else if token.text == "@" {
                        after_at = true;
                    }
                }
            }
            ObjcSkip::ProtocolHeader => {
                if token.is_newline() {
                    skip = ObjcSkip::Declaration;
                } else if token.is_code() {
                    if token.text == "(" {
                        skip = ObjcSkip::ProtocolExpr;
                    } else if token.text == ";" {
                        skip = ObjcSkip::None;
                    }
                }
            }
            ObjcSkip::ProtocolExpr => {
                if token.is_code() && token.text == ")" {
                    skip = ObjcSkip::None;
                }
            }
        }
        if !suppressed
            && starts_line
            && matches!(token.text.as_str(), "-" | "+")
            && pending_method.is_none()
            && active_method.is_none()
        {
            pending_method = objc_method(&tokens, index, context.current_line);
            if pending_method.is_some() {
                pending = None;
            }
        }

        if !suppressed
            && pending.is_none()
            && pending_method.is_none()
            && active_method.is_none()
            && token.text == "("
        {
            pending = c_function(&tokens, index, context.current_line);
        }

        let processed = context.process_token(token);
        if let Some(processed_tok) = &processed {
            let adj = rvalue.process(processed_tok);
            if adj != 0 {
                context.add_condition(adj);
            }
        }
        let actual_line = context.current_line;

        if pending_method
            .as_ref()
            .is_some_and(|method| method.selector_start == index)
        {
            let method = pending_method.take().expect("pending Objective-C method");
            let first_name = tokens[index].text.clone();
            context.current_line = method.start_line;
            context.start_function(&first_name);
            context.current_line = actual_line;
            active_method = Some(ActiveMethod {
                body_open: method.body_open,
                body_close: method.body_close,
                events: method.events,
            });
        }

        if let Some(active) = active_method.as_ref() {
            if let Some(event) = active.events.iter().find(|event| event.index() == index) {
                match event {
                    MethodEvent::Name { name, long_name, .. } => {
                        context.current_function.name = name.clone();
                        context.current_function.long_name = long_name.clone();
                    }
                    MethodEvent::LongName { long_name, .. } => {
                        context.current_function.long_name = long_name.clone();
                    }
                }
            }
        }

        if let Some(processed) = processed {
            match processed.text.as_str() {
                "{" => {
                    if active_method
                        .as_ref()
                        .is_some_and(|method| method.body_open == index)
                    {
                        // The method's own brace closes its function nesting.
                    } else if let Some(declaration) = pending.take() {
                        let declaration_tokens = code_token_count(
                            &tokens[declaration.start_index..=index],
                        );
                        context.current_line = declaration.start_line;
                        context.start_function_with_tokens(
                            &declaration.name,
                            &tokens[declaration.start_index..=index],
                            declaration.start_line,
                        );
                        context.set_declaration_token_count(declaration_tokens);
                        context.current_line = actual_line;
                        context.add_to_long_name("(");
                        for parameter in parameter_tokens(
                            &tokens[declaration.open + 1..declaration.close],
                        ) {
                            context.parameter(&parameter, None);
                        }
                        context.add_to_long_name(")");
                    } else {
                        context.add_bare_nesting();
                    }
                }
                "}" => {
                    context.pop_nesting();
                    if active_method
                        .as_ref()
                        .is_some_and(|method| method.body_close == index)
                    {
                        active_method = None;
                    }
                }
                ";" => {
                    pending = None;
                    pending_method = None;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

impl MethodEvent {
    fn index(&self) -> usize {
        match self {
            Self::Name { index, .. } | Self::LongName { index, .. } => *index,
        }
    }
}

fn c_function(
    tokens: &[Token],
    open: usize,
    start_line: i64,
) -> Option<PendingDeclaration> {
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let after = next_code(tokens, close + 1)?;
    if tokens[after].text != "{" && tokens[after].text != ";" {
        return None;
    }
    let name_index = previous_code(tokens, open)?;
    if !is_code(&tokens[name_index])
        || !is_identifier(&tokens[name_index].text)
        || is_control_keyword(&tokens[name_index].text)
    {
        return None;
    }
    Some(PendingDeclaration {
        name: tokens[name_index].text.clone(),
        open,
        close,
        start_index: name_index,
        start_line,
    })
}

fn objc_method(
    tokens: &[Token],
    sign: usize,
    start_line: i64,
) -> Option<PendingMethod> {
    let return_open = next_code(tokens, sign + 1)?;
    if tokens[return_open].text != "(" {
        return None;
    }
    let return_close = matching_delimiter(tokens, return_open, "(", ")")?;
    let selector_start = next_code(tokens, return_close + 1)?;
    if !is_identifier(&tokens[selector_start].text) {
        return None;
    }

    let mut events = Vec::new();
    let mut selector_name = tokens[selector_start].text.clone();
    let mut long_name = selector_name.clone();
    let mut cursor = next_code(tokens, selector_start + 1)?;
    let body_open = loop {
        if tokens[cursor].text == "{" {
            break cursor;
        }
        if tokens[cursor].text != ":" {
            return None;
        }

        selector_name.push(':');
        long_name.push(':');
        events.push(MethodEvent::Name {
            index: cursor,
            name: selector_name.clone(),
            long_name: long_name.clone(),
        });

        let type_open = next_code(tokens, cursor + 1)?;
        if tokens[type_open].text != "(" {
            return None;
        }
        let type_close = matching_delimiter(tokens, type_open, "(", ")")?;
        let type_tokens = tokens[type_open + 1..type_close]
            .iter()
            .filter(|token| is_code(token))
            .map(|token| token.text.clone())
            .collect::<Vec<_>>()
            .join(" ");
        long_name.push_str(&format!("( {type_tokens} )"));
        events.push(MethodEvent::LongName {
            index: type_close,
            long_name: long_name.clone(),
        });

        let after_type = next_code(tokens, type_close + 1)?;
        cursor = if is_identifier(&tokens[after_type].text) {
            next_code(tokens, after_type + 1)?
        } else {
            after_type
        };
        if tokens[cursor].text == "{" {
            break cursor;
        }
        if !is_identifier(&tokens[cursor].text) {
            return None;
        }
        selector_name.push(' ');
        selector_name.push_str(&tokens[cursor].text);
        long_name.push(' ');
        long_name.push_str(&tokens[cursor].text);
        events.push(MethodEvent::Name {
            index: cursor,
            name: selector_name.clone(),
            long_name: long_name.clone(),
        });
        cursor = next_code(tokens, cursor + 1)?;
    };

    Some(PendingMethod {
        selector_start,
        body_open,
        body_close: matching_delimiter(tokens, body_open, "{", "}")?,
        events,
        start_line,
    })
}

fn is_identifier(token: &str) -> bool {
    let mut characters = token.chars();
    characters
        .next()
        .is_some_and(|character| character.is_alphabetic() || character == '_')
        && characters.all(|character| character.is_alphanumeric() || character == '_')
}

fn is_control_keyword(token: &str) -> bool {
    matches!(
        token,
        "if" | "for" | "while" | "switch" | "catch" | "return" | "sizeof" | "else" | "do"
            | "requires"
    )
}
