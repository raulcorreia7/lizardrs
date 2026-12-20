use super::common::{
    code_token_count, is_code, matching_delimiter, next_code, previous_code,
};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_family, Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["c", "cpp", "cc", "cxx", "h", "hh", "hpp"],
    language_names: &["cpp", "c"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "case", "?"],
    tokenize: tokenize_c_family,
    analyze,
};

struct PendingDeclaration {
    name: String,
    parameters: Vec<ParameterPart>,
    start_line: i64,
    start_index: usize,
    suffix: String,
}

struct ParameterPart {
    text: String,
    nested: bool,
}

#[derive(Clone, Copy)]
pub struct ClikeProfile {
    pub initializer_list_colons: bool,
    pub operator_declarations: bool,
    pub rvalue_references: bool,
    pub bracket_attributes: bool,
}

pub const CPP_PROFILE: ClikeProfile = ClikeProfile {
    initializer_list_colons: true,
    operator_declarations: true,
    rvalue_references: true,
    bracket_attributes: true,
};

pub const JAVA_PROFILE: ClikeProfile = ClikeProfile {
    initializer_list_colons: false,
    operator_declarations: false,
    rvalue_references: false,
    bracket_attributes: false,
};

pub const CSHARP_PROFILE: ClikeProfile = ClikeProfile {
    initializer_list_colons: true,
    operator_declarations: true,
    rvalue_references: false,
    bracket_attributes: true,
};

pub const DART_PROFILE: ClikeProfile = ClikeProfile {
    initializer_list_colons: true,
    operator_declarations: true,
    rvalue_references: false,
    bracket_attributes: true,
};

pub const TTCN_PROFILE: ClikeProfile = ClikeProfile {
    initializer_list_colons: false,
    operator_declarations: false,
    rvalue_references: false,
    bracket_attributes: false,
};

pub fn analyze(
    filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    analyze_with_profile(filename, tokens, context, CPP_PROFILE)
}

pub fn analyze_with_profile(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
    profile: ClikeProfile,
) -> Result<(), String> {
    let tokens = preprocess_c_like(tokens, context, profile);
    analyze_impl(&[], tokens, context, profile)
}

fn preprocess_c_like(
    mut tokens: Vec<Token>,
    context: &mut AnalysisContext,
    profile: ClikeProfile,
) -> Vec<Token> {
    if profile.rvalue_references {
        mark_rvalue_references(&mut tokens);
    }
    let mut result = Vec::new();
    let mut tilde = false;
    for token in tokens {
        if tilde {
            result.push(Token::new(format!("~{}", token.text)));
            tilde = false;
            continue;
        }
        if token.text == "~" {
            tilde = true;
            continue;
        }
        if token.is_whitespace() && !token.is_newline() {
            continue;
        }
        if token.kind == TokenKind::Preprocessor {
            preprocess_macro(&token, context, &mut result);
        } else {
            result.push(token);
        }
    }
    result
}

fn mark_rvalue_references(tokens: &mut [Token]) {
    for index in 0..tokens.len() {
        if tokens[index].text != "&&" {
            continue;
        }
        let previous = (0..index).rev().find(|previous| {
            tokens[*previous].is_code() && !tokens[*previous].text.trim().is_empty()
        });
        let next = (index + 1..tokens.len()).find(|next| {
            tokens[*next].is_code() && !tokens[*next].text.trim().is_empty()
        });
        let ref_qualifier = next.is_some_and(|next| tokens[next].text == "{")
            && previous.is_some_and(|previous| {
                tokens[previous].text == ")"
                    || (tokens[previous].text == "const"
                        && (0..previous).rev().find(|before| {
                            tokens[*before].is_code()
                                && !tokens[*before].text.trim().is_empty()
                        }).is_some_and(|before| tokens[before].text == ")"))
            });
        if ref_qualifier {
            tokens[index].ignored_condition = true;
            continue;
        }
        if next.is_some_and(|next| tokens[next].text == ">")
            && previous.is_some_and(|previous| {
                tokens[previous].text.chars().next().is_some_and(|character| {
                    character.is_alphabetic() || matches!(character, '_' | '$')
                }) || matches!(tokens[previous].text.as_str(), ">" | ")" | "]")
            })
        {
            tokens[index].ignored_condition = true;
            continue;
        }
        if tokens[index].space_before {
            continue;
        }
        if previous.is_some_and(|previous| {
            tokens[previous]
                .text
                .chars()
                .next()
                .is_some_and(|character| character.is_alphabetic() || character == '_')
        }) && next.is_some_and(|next| tokens[next].space_before)
        {
            tokens[index].ignored_condition = true;
        }
    }
}

fn preprocess_macro(token: &Token, context: &mut AnalysisContext, result: &mut Vec<Token>) {
    let text = token.text.strip_prefix('#').unwrap_or(&token.text);
    let text = text.trim_start();
    let name_end = text
        .find(|character: char| !character.is_alphanumeric() && character != '_')
        .unwrap_or(text.len());
    let name = &text[..name_end];
    let remainder = text[name_end..].trim_start();
    if matches!(name, "if" | "ifdef" | "elif") {
        let mut condition = Token::new(format!("#{name}"));
        condition.kind = TokenKind::Preprocessor;
        result.push(condition);
    }
    if name == "include" {
        result.push(Token::new("#include"));
        result.push(Token::new(if remainder.is_empty() {
            "\"\""
        } else {
            remainder
        }));
    }
    for _ in 0..remainder.matches('\n').count() {
        result.push(Token::newline());
    }
}

pub(crate) fn analyze_keywords(
    keywords: &[&str],
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
    profile: ClikeProfile,
) -> Result<(), String> {
    analyze_impl(keywords, tokens, context, profile)
}

fn analyze_impl(
    keywords: &[&str],
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
    profile: ClikeProfile,
) -> Result<(), String> {
    let mut pending: Option<PendingDeclaration> = None;
    let mut pending_namespace = false;
    let mut namespace_name = String::new();
    let mut namespace_attribute_depth = 0_usize;
    let mut index = 0;

    while index < tokens.len() {
        let token = tokens[index].clone();
        if pending.is_none() && context.current_function.name == "*global*" {
            if keywords.is_empty() && profile.operator_declarations && token.text == "operator" {
                pending = operator_declaration(
                    &tokens,
                    index,
                    context.current_line,
                    profile,
                );
            } else if keywords.is_empty() && token.text == "(" {
                pending = function_declaration(&tokens, index, profile).map(|(name, end, start_index)| {
                    PendingDeclaration {
                        name,
                        parameters: c_like_parameter_tokens(&tokens[index + 1..end]),
                        start_line: context.current_line,
                        start_index,
                        suffix: ref_qualifier_suffix(&tokens, end, profile),
                    }
                });
            } else if keywords.iter().any(|keyword| token.text == *keyword) {
                pending = keyword_declaration(&tokens, index, profile).map(|(name, open, end, start_index)| {
                    PendingDeclaration {
                        name,
                        parameters: c_like_parameter_tokens(&tokens[open + 1..end]),
                        start_line: context.current_line,
                        start_index,
                        suffix: ref_qualifier_suffix(&tokens, end, profile),
                    }
                });
            }
        }
        if is_code(&token) && is_namespace_keyword(&token.text) {
            pending_namespace = true;
            namespace_name.clear();
            namespace_attribute_depth = 0;
        } else if pending_namespace && is_code(&token) {
            if namespace_attribute_depth > 0 {
                match token.text.as_str() {
                    "[" => namespace_attribute_depth += 1,
                    "]" => namespace_attribute_depth = namespace_attribute_depth.saturating_sub(1),
                    _ => {}
                }
            } else if profile.bracket_attributes && token.text == "[" {
                namespace_attribute_depth = 1;
            } else if token.text != "{" && namespace_name.is_empty() {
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
                        if context.current_function.name == "*global*" {
                            context.current_function.token_count -= declaration_tokens as i64;
                        }
                        context.start_function_with_tokens(
                            &declaration.name,
                            &tokens[declaration.start_index..=index],
                            declaration.start_line,
                        );
                        context.set_declaration_token_count(declaration_tokens);
                        let opening_line_advance = actual_line - declaration.start_line;
                        if opening_line_advance > 0 {
                            context.current_function.nloc += opening_line_advance;
                        }
                        context.current_line = actual_line;
                        context.add_to_long_name("(");
                        for parameter in declaration.parameters {
                            if parameter.nested {
                                context.add_to_long_name(&parameter.text);
                            } else {
                                context.parameter(&parameter.text, None);
                            }
                        }
                        context.add_to_long_name(")");
                        if !declaration.suffix.is_empty() {
                            context.add_to_long_name(&declaration.suffix);
                        }
                    } else if pending_namespace {
                        context.add_namespace(&namespace_name);
                        pending_namespace = false;
                    } else {
                        context.add_bare_nesting();
                    }
                }
                "}" => context.pop_nesting(),
                ";" => {
                    let abandoned = pending.take().is_some();
                    pending_namespace = false;
                    if abandoned {
                        context.abandon_declaration();
                    }
                }
                _ => {}
            }
        }
        index += 1;
    }
    context.discard_unclosed_function = context.current_function.name != "*global*";
    Ok(())
}

fn function_declaration(
    tokens: &[Token],
    open: usize,
    profile: ClikeProfile,
) -> Option<(String, usize, usize)> {
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let after = declaration_after(tokens, close, profile)?;
    let mut name_index = previous_code(tokens, open)?;
    let generic = tokens[name_index].text == ">";
    if !matches!(
        tokens[after].text.as_str(),
        "{" | ";" | "=" | "const" | "noexcept" | "->" | "throw" | "throws" | "override"
            | "final" | "requires" | "&" | "&&"
    ) && !(generic && tokens[after].text == "where")
        && !(profile.initializer_list_colons && tokens[after].text == ":")
    {
        return None;
    }
    let mut generic_name = String::new();
    if generic {
        let mut depth = 0_usize;
        let mut generic_open = None;
        for index in (0..=name_index).rev() {
            if !is_code(&tokens[index]) {
                continue;
            }
            match tokens[index].text.as_str() {
                ">" => depth += 1,
                "<" => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        generic_open = Some(index);
                        break;
                    }
                }
                _ => {}
            }
        }
        let generic_open = generic_open?;
        let generic_end = name_index;
        name_index = previous_code(tokens, generic_open)?;
        generic_name = tokens[generic_open..=generic_end]
            .iter()
            .filter(|token| is_code(token))
            .map(|token| token.text.as_str())
            .collect();
    }
    let base_name = &tokens[name_index].text;
    if is_control_keyword(base_name)
        || !is_valid_function_name(base_name)
        || !is_code(&tokens[name_index])
    {
        return None;
    }
    let mut start_index = name_index;
    let mut name = format!("{base_name}{generic_name}");
    while let Some(scope) = previous_code(tokens, start_index) {
        if tokens[scope].text != "::" {
            break;
        }
        let Some(before_scope) = previous_code(tokens, scope) else {
            break;
        };
        if !is_code(&tokens[before_scope])
            || !is_valid_function_name(&tokens[before_scope].text)
        {
            break;
        }
        start_index = before_scope;
        name = format!("{}::{name}", tokens[before_scope].text);
    }
    Some((name, close, start_index))
}

fn operator_declaration(
    tokens: &[Token],
    operator: usize,
    start_line: i64,
    profile: ClikeProfile,
) -> Option<PendingDeclaration> {
    let mut cursor = next_code(tokens, operator + 1)?;
    let open = if tokens[cursor].text == "(" {
        let name_close = matching_delimiter(tokens, cursor, "(", ")")?;
        let actual_open = next_code(tokens, name_close + 1)?;
        if tokens[actual_open].text != "(" {
            return None;
        }
        actual_open
    } else {
        loop {
            if tokens[cursor].text == "(" {
                break;
            }
            if matches!(tokens[cursor].text.as_str(), ";" | "{" | "}") {
                return None;
            }
            cursor = next_code(tokens, cursor + 1)?;
        }
        cursor
    };
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let after = declaration_after(tokens, close, profile)?;
    if !matches!(
        tokens[after].text.as_str(),
        "{" | ";" | "=" | "const" | "noexcept" | "->" | "throw" | "throws" | "override"
            | "final" | "requires" | "&" | "&&"
    ) && !(profile.initializer_list_colons && tokens[after].text == ":") {
        return None;
    }
    let mut start_index = operator;
    while let Some(scope) = previous_code(tokens, start_index) {
        if tokens[scope].text != "::" {
            break;
        }
        let Some(before_scope) = previous_code(tokens, scope) else {
            break;
        };
        if !is_code(&tokens[before_scope])
            || !is_valid_function_name(&tokens[before_scope].text)
        {
            break;
        }
        start_index = before_scope;
    }
    let mut name = String::new();
    for token in tokens[start_index..operator].iter().filter(|token| is_code(token)) {
        name.push_str(&token.text);
    }
    name.push_str("operator");
    for token in tokens[operator + 1..open].iter().filter(|token| is_code(token)) {
        name.push(' ');
        name.push_str(&token.text);
    }
    Some(PendingDeclaration {
        name,
        parameters: c_like_parameter_tokens(&tokens[open + 1..close]),
        start_line,
        start_index,
        suffix: ref_qualifier_suffix(tokens, close, profile),
    })
}

fn keyword_declaration(
    tokens: &[Token],
    keyword: usize,
    profile: ClikeProfile,
) -> Option<(String, usize, usize, usize)> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) || tokens[name_index].text == "(" {
        return None;
    }
    let open = next_code(tokens, name_index + 1)?;
    if tokens[open].text != "(" {
        return None;
    }
    let close = matching_delimiter(tokens, open, "(", ")")?;
    let after = declaration_after(tokens, close, profile)?;
    if tokens[after].text == ";" || super::brace::function_body_open(tokens, close).is_none() {
        return None;
    }
    Some((tokens[name_index].text.clone(), open, close, keyword))
}

fn declaration_after(
    tokens: &[Token],
    close: usize,
    profile: ClikeProfile,
) -> Option<usize> {
    let mut index = next_code(tokens, close + 1)?;
    while profile.bracket_attributes && tokens[index].text == "[" {
        index = matching_delimiter(tokens, index, "[", "]")?;
        index = next_code(tokens, index + 1)?;
    }
    Some(index)
}

fn ref_qualifier_suffix(
    tokens: &[Token],
    close: usize,
    profile: ClikeProfile,
) -> String {
    let mut suffix = String::new();
    let mut index = next_code(tokens, close + 1);
    while let Some(current) = index {
        if profile.bracket_attributes && tokens[current].text == "[" {
            let Some(end) = matching_delimiter(tokens, current, "[", "]") else {
                break;
            };
            index = next_code(tokens, end + 1);
            continue;
        }
        match tokens[current].text.as_str() {
            "const" if suffix.is_empty() => suffix.push_str(" const"),
            "&" | "&&" => {
                suffix.push(' ');
                suffix.push_str(&tokens[current].text);
            }
            _ => break,
        }
        index = next_code(tokens, current + 1);
    }
    suffix
}

fn c_like_parameter_tokens(tokens: &[Token]) -> Vec<ParameterPart> {
    let mut parameters = Vec::new();
    let mut brackets = vec!['('];
    for token in tokens.iter().filter(|token| is_code(token)) {
        let text = token.text.as_str();
        let opening = matches!(text, "(" | "<" | "<:");
        let closing = matches!(text, ")" | ">" | ":>");
        let nested = brackets.len() > 1 || opening || closing;
        if opening {
            brackets.push(text.chars().next().expect("nonempty delimiter"));
        } else if closing && brackets.len() > 1 {
            brackets.pop();
        }
        if !nested && text == "void" {
            continue;
        }
        parameters.push(ParameterPart {
            text: text.to_owned(),
            nested,
        });
    }
    parameters
}

fn is_valid_function_name(name: &str) -> bool {
    name.chars().next().is_some_and(|character| {
        character.is_alphabetic() || matches!(character, '_' | '~')
    }) || name == "operator"
}

fn is_control_keyword(token: &str) -> bool {
    matches!(
        token,
        "if" | "for" | "while" | "switch" | "catch" | "return" | "sizeof" | "else" | "do"
            | "requires"
    )
}

fn is_namespace_keyword(token: &str) -> bool {
    matches!(token, "class" | "struct" | "namespace" | "union" | "interface")
}
