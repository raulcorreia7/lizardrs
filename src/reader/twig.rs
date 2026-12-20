use super::common::{is_code, matching_delimiter, next_code, previous_code};
use crate::analysis::AnalysisContext;
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token, TokenKind};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["twig"],
    language_names: &["twig"],
    conditions: &["if", "elseif", "for", "and", "or", "?"],
    tokenize,
    tokenize_with_filename: None,
    conditions_case_insensitive: false,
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
    let outside = context
        .extensions
        .iter()
        .any(|extension| extension.name() == "outside");
    if !template_has_code && !outside {
        context.forgive = true;
    }
    Ok(())
}

fn is_tag_name(tokens: &[Token], index: usize) -> bool {
    previous_code(tokens, index)
        .is_some_and(|previous| tokens[previous].text == "{%")
}

fn is_foreign_tag(text: &str) -> bool {
    matches!(
        text,
        "elif" | "foreach" | "while" | "do" | "try" | "catch" | "switch"
            | "finally" | "except" | "with"
    )
}

fn is_foreign_name(text: &str) -> bool {
    is_foreign_tag(text) || matches!(text, "return" | "goto")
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
        let comment = source[position..].find("{#");
        let mut start = None;
        let mut kind = "";
        for (candidate, candidate_kind) in [
            (output, "output"),
            (statement, "statement"),
            (comment, "comment"),
        ] {
            if let Some(candidate) = candidate {
                if start.is_none_or(|current| candidate < current) {
                    start = Some(candidate);
                    kind = candidate_kind;
                }
            }
        }
        let Some(start) = start else {
            emit_text(&source[position..], &mut result);
            break;
        };
        let start = position + start;
        emit_text(&source[position..start], &mut result);
        if kind == "comment" {
            let content_start = start + 2;
            let end = source[content_start..]
                .find("#}")
                .map(|relative| content_start + relative + 2)
                .unwrap_or(source.len());
            let mut token = Token::new(&source[start..end]);
            token.kind = TokenKind::Comment;
            result.push(token);
            position = end;
            continue;
        }
        let (open, close) = if kind == "output" { ("{{", "}}") } else { ("{%", "%}") };
        let content_start = start + open.len();
        let Some(relative_end) = source[content_start..].find(close) else {
            result.push(Token::new(open));
            result.extend(tokenize_c_like(&source[content_start..]));
            break;
        };
        let content_end = content_start + relative_end;
        if kind == "statement" {
            if let Some(word) = verbatim_word(&source[content_start..content_end]) {
                position = emit_verbatim(source, word, content_start, content_end, &mut result);
                continue;
            }
        }
        result.push(Token::new(open));
        result.extend(tokenize_c_like(&source[content_start..content_end]));
        result.push(Token::new(";"));
        position = content_end + close.len();
    }
    normalize_tokens(&mut result);
    normalize_calls(&mut result);
    normalize_tag_delimiters(&mut result);
    result
}

fn normalize_tag_delimiters(tokens: &mut [Token]) {
    let mut structures: Vec<String> = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].text != "{%" {
            index += 1;
            continue;
        }
        let Some(tag_index) = next_code(tokens, index + 1) else {
            index += 1;
            continue;
        };
        let tag = tokens[tag_index].text.clone();
        let mut end = tag_index + 1;
        while end < tokens.len() && tokens[end].text != ";" {
            end += 1;
        }
        if end == tokens.len() {
            break;
        }
        let top = structures.last().cloned();
        match tag.as_str() {
            "if" | "for" => {
                structures.push(tag);
                tokens[end].text = "{".to_owned();
            }
            "guard" => structures.push(tag),
            "endguard" if top.as_deref() == Some("guard") => {
                structures.pop();
            }
            "elseif" if top.as_deref() == Some("if") => {
                tokens[index].text = "}".to_owned();
                tokens[end].text = "{".to_owned();
            }
            "else" if matches!(top.as_deref(), Some("if" | "for")) => {
                tokens[index].text = "}".to_owned();
                tokens[end].text = "{".to_owned();
            }
            "endif" if top.as_deref() == Some("if") => {
                structures.pop();
                tokens[index].text = "}".to_owned();
            }
            "endfor" if top.as_deref() == Some("for") => {
                structures.pop();
                tokens[index].text = "}".to_owned();
            }
            _ => {}
        }
        index = end + 1;
    }
}

fn normalize_calls(tokens: &mut [Token]) {
    let mut units: Vec<(String, String)> = Vec::new();
    let mut kinds: Vec<(String, Vec<String>)> = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        if !matches!(tokens[index].text.as_str(), "{{" | "{%") {
            index += 1;
            continue;
        }
        let statement = tokens[index].text == "{%";
        let Some(tag_index) = next_code(tokens, index + 1) else {
            index += 1;
            continue;
        };
        let tag = tokens[tag_index].text.clone();
        let mut end = tag_index + 1;
        while end < tokens.len() && tokens[end].text != ";" {
            end += 1;
        }
        let start = if statement { tag_index + 1 } else { index + 1 };
        for token in &mut tokens[start..end] {
            match token.text.as_str() {
                "_self" => token.text = "self".to_owned(),
                "{" => token.text = "[".to_owned(),
                "}" => token.text = "]".to_owned(),
                _ => {}
            }
        }
        for position in start..end {
            if !is_code(&tokens[position]) {
                continue;
            }
            let next = next_code(tokens, position + 1);
            if !next.is_some_and(|next| next < end && tokens[next].text == "(") {
                continue;
            }
            let previous = previous_code(tokens, position).map(|previous| tokens[previous].text.as_str());
            let kind = kinds
                .iter()
                .find(|(name, _)| name == &tokens[position].text)
                .and_then(|(_, kinds)| kinds.last());
            let filter = previous == Some("|");
            let block_call = kind.is_some_and(|kind| kind == "block")
                && !matches!(previous, Some("." | "?."));
            if filter || block_call {
                tokens[position].text = format!("'{}'", tokens[position].text);
            }
        }
        if statement && matches!(tag.as_str(), "block" | "macro") {
            if let Some(name_index) = next_code(tokens, tag_index + 1) {
                let words = (tag_index..end).filter(|index| is_code(&tokens[*index])).count();
                if name_index < end && (tag == "macro" || words == 2) {
                    let name = tokens[name_index].text.clone();
                    units.push((tag.clone(), name.clone()));
                    if let Some((_, stack)) = kinds
                        .iter_mut()
                        .find(|(existing, _)| existing == &name)
                    {
                        stack.push(tag.clone());
                    } else {
                        kinds.push((name, vec![tag.clone()]));
                    }
                }
            }
        } else if statement && matches!(tag.as_str(), "endblock" | "endmacro") {
            let kind = if tag == "endblock" { "block" } else { "macro" };
            if units.last().is_some_and(|(unit, _)| unit == kind) {
                let (_, name) = units.pop().expect("checked unit");
                if let Some(position) = kinds.iter().position(|(candidate, _)| candidate == &name) {
                    let stack = &mut kinds[position].1;
                    stack.pop();
                    if stack.is_empty() {
                        kinds.remove(position);
                    }
                }
            }
        }
        index = end + 1;
    }
}

fn normalize_tokens(tokens: &mut Vec<Token>) {
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].text == "?" {
            let mut colon = index + 1;
            while colon < tokens.len()
                && (tokens[colon].is_whitespace() || tokens[colon].is_newline())
            {
                colon += 1;
            }
            if colon < tokens.len() && tokens[colon].text == ":" {
                tokens[index].text = "?:".to_owned();
                tokens[index].ignored_condition = true;
                tokens.remove(colon);
            }
        }
        index += 1;
    }

    index = 0;
    while index < tokens.len() {
        if !matches!(tokens[index].text.as_str(), "{{" | "{%") {
            index += 1;
            continue;
        }
        let statement = tokens[index].text == "{%";
        let mut cursor = index + 1;
        let mut tag = String::new();
        if statement {
            while cursor < tokens.len() && !is_code(&tokens[cursor]) {
                cursor += 1;
            }
            if cursor < tokens.len() {
                tag = tokens[cursor].text.clone();
                if is_foreign_tag(&tag) {
                    tokens[cursor].member_name = true;
                    tokens[cursor].ignored_condition = true;
                }
                cursor += 1;
            }
        }
        let mut in_seen = false;
        let mut first_expression = true;
        while cursor < tokens.len() && tokens[cursor].text != ";" {
            if is_code(&tokens[cursor]) && !tokens[cursor].text.trim().is_empty() {
                let text = tokens[cursor].text.clone();
                let previous = previous_code(tokens, cursor);
                let next = next_code(tokens, cursor + 1);
                let tag_keyword = matches!(text.as_str(), "if" | "elseif" | "else" | "for");
                let foreign_name = is_foreign_name(&text);
                let keyword = matches!(text.as_str(), "if" | "elseif" | "else" | "for" | "and" | "or");
                let before_separator = keyword
                    && next.is_some_and(|next| matches!(tokens[next].text.as_str(), ":" | "="));
                let member = previous.is_some_and(|previous| {
                    matches!(tokens[previous].text.as_str(), "." | "?.")
                });
                let unit_name = first_expression
                    && matches!(tag.as_str(), "block" | "endblock" | "macro" | "endmacro")
                    && keyword;
                let for_condition = tag == "for" && text == "if" && in_seen;
                if ((tag_keyword || foreign_name) && !for_condition)
                    || before_separator
                    || member
                    || unit_name
                {
                    tokens[cursor].ignored_condition = true;
                }
                if foreign_name && !for_condition {
                    tokens[cursor].member_name = true;
                }
                if tag == "for" && text == "in" {
                    in_seen = true;
                }
                first_expression = false;
            }
            cursor += 1;
        }
        index = cursor;
    }
}

fn verbatim_word(content: &str) -> Option<&str> {
    let word = content.trim_matches(|character: char| {
        character.is_whitespace() || matches!(character, '-' | '~')
    });
    matches!(word, "verbatim" | "raw").then_some(word)
}

fn emit_verbatim(
    source: &str,
    word: &str,
    content_start: usize,
    content_end: usize,
    result: &mut Vec<Token>,
) -> usize {
    let end = find_verbatim_end(source, content_end + 2, word);
    let text_end = end.map(|(start, _)| start).unwrap_or(source.len());
    let opening = &source[content_start..content_end];
    let word_start = opening.find(word).unwrap_or(0);
    result.push(Token::new("{%"));
    push_newlines(&opening[..word_start], result);
    result.push(Token::new(word));
    push_newlines(&opening[word_start + word.len()..], result);
    result.push(Token::new(";"));
    emit_text(&source[content_end + 2..text_end], result);
    if let Some((start, end)) = end {
        let closing = &source[start + 2..end - 2];
        let name = format!("end{word}");
        let name_start = closing.find(&name).unwrap_or(0);
        result.push(Token::new("{%"));
        push_newlines(&closing[..name_start], result);
        result.push(Token::new(name));
        push_newlines(&closing[name_start + word.len() + 3..], result);
        result.push(Token::new(";"));
        end
    } else {
        source.len()
    }
}

fn find_verbatim_end(source: &str, mut cursor: usize, word: &str) -> Option<(usize, usize)> {
    while let Some(relative) = source[cursor..].find("{%") {
        let open = cursor + relative;
        let content_start = open + 2;
        let relative_end = source[content_start..].find("%}")?;
        let content_end = content_start + relative_end;
        let content = source[content_start..content_end]
            .trim_matches(|character: char| character.is_whitespace() || matches!(character, '-' | '~'));
        if content.strip_prefix("end") == Some(word) {
            return Some((open, content_end + 2));
        }
        cursor = content_end + 2;
    }
    None
}

fn push_newlines(text: &str, result: &mut Vec<Token>) {
    for _ in text.matches('\n') {
        result.push(Token::newline());
    }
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
