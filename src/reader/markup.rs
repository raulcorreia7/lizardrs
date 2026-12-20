use super::common::is_code;
use super::javascript;
use crate::analysis::AnalysisContext;
use crate::model::FunctionInfo;
use crate::token::{tokenize_javascript, tokenize_tsx, Token, TokenKind};

const TEXT_ELEMENTS: &[&str] = &["script", "style", "textarea", "title"];
const VOID_TAGS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

pub(crate) fn tokenize(source: &str) -> Vec<Token> {
    tokenize_markup(source, false)
}

pub(crate) fn tokenize_svelte(source: &str) -> Vec<Token> {
    tokenize_markup(source, true)
}

#[derive(Clone, Debug)]
struct ScriptBlock {
    tag_start: usize,
    code_start: usize,
    code_end: usize,
}

fn is_text_element(name: &str) -> bool {
    TEXT_ELEMENTS
        .iter()
        .any(|t| t.eq_ignore_ascii_case(name))
}

fn is_void_tag(name: &str) -> bool {
    VOID_TAGS.contains(&name)
}

// =========================================================================
// Attribute parsing & HTML entity decoding (mirroring vue.py + svelte.py)
// =========================================================================

fn parse_attributes(tag: &str) -> Vec<(String, String)> {
    // Matches _ATTRIBUTE = ([^\s"'<>/=]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]*)))?
    // starting at index 1 (right after '<')
    let mut attrs = Vec::new();
    let bytes = tag.as_bytes();
    let len = bytes.len();
    let mut i = if len > 0 { 1 } else { 0 };
    while i < len {
        // Skip anything not starting an attribute name
        while i < len {
            let b = bytes[i];
            if b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'<' | b'>' | b'/' | b'=') {
                i += 1;
            } else {
                break;
            }
        }
        if i >= len {
            break;
        }
        let key_start = i;
        while i < len {
            let b = bytes[i];
            if b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'<' | b'>' | b'/' | b'=') {
                break;
            }
            i += 1;
        }
        let key = tag[key_start..i].to_owned();
        let after_key = i;
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let value = if i < len && bytes[i] == b'=' {
            i += 1;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let vstart = i;
                while i < len && bytes[i] != quote {
                    i += 1;
                }
                let v = tag[vstart..i].to_owned();
                if i < len {
                    i += 1;
                }
                v
            } else {
                let vstart = i;
                while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                tag[vstart..i].to_owned()
            }
        } else {
            i = after_key;
            String::new()
        };
        attrs.push((key, value));
    }
    attrs
}

fn get_attribute(tag: &str, name_lower: &str) -> Option<String> {
    parse_attributes(tag)
        .into_iter()
        .skip(1) // skip tag name
        .find(|(k, _)| k.eq_ignore_ascii_case(name_lower))
        .map(|(_, v)| v)
}

fn has_v_pre(tag: &str, name: &str) -> bool {
    if !tag.contains("v-pre") || is_void_tag(name) || is_text_element(name) {
        return false;
    }
    let start_offset = 1 + name.len();
    if start_offset >= tag.len() {
        return false;
    }
    parse_attributes(&tag[start_offset - 1..])
        .into_iter()
        .any(|(k, _)| k == "v-pre")
}

pub(crate) fn script_lang(tag: &str) -> String {
    get_attribute(tag, "lang")
        .map(|v| v.to_ascii_lowercase())
        .unwrap_or_else(|| "js".to_owned())
}

pub(crate) fn is_module_script(tag: &str) -> bool {
    let attrs = parse_attributes(tag);
    for (k, v) in attrs.into_iter().skip(1) {
        if k == "module" {
            return true;
        }
        if k == "context" && decode_html_entities(&v) == "module" {
            return true;
        }
    }
    false
}

fn decode_html_entities(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            let decoded = if let Some(num) = entity.strip_prefix('#') {
                let (radix, digits) = if let Some(hex) =
                    num.strip_prefix('x').or_else(|| num.strip_prefix('X'))
                {
                    (16, hex)
                } else {
                    (10, num)
                };
                let trimmed = digits.trim_start_matches('0');
                let trimmed = if trimmed.is_empty() { "0" } else { trimmed };
                u32::from_str_radix(trimmed, radix)
                    .ok()
                    .and_then(char::from_u32)
            } else {
                match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => None,
                }
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

// =========================================================================
// Vue / Svelte shared script block finder (exact mirror of vue.py)
// =========================================================================

enum MarkupToken<'a> {
    Comment { start: usize, end: usize },
    Interpolation { start: usize, end: usize },
    Cdata { start: usize, end: usize },
    Tag {
        start: usize,
        end: usize,
        closing: bool,
        name: &'a str,
        raw: &'a str,
    },
}

fn next_markup_item<'a>(source: &'a str, mut pos: usize, v_pre_mode: bool) -> Option<MarkupToken<'a>> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    while pos < len {
        let b = bytes[pos];
        if !v_pre_mode && b == b'{' && pos + 1 < len && bytes[pos + 1] == b'{' {
            if let Some(close) = source[pos + 2..].find("}}") {
                return Some(MarkupToken::Interpolation {
                    start: pos,
                    end: pos + 2 + close + 2,
                });
            }
        }
        if b == b'<' {
            // Comment <!-- ... -->
            if source[pos..].starts_with("<!--") {
                let end = source[pos + 4..]
                    .find("-->")
                    .map_or(len, |rel| pos + 4 + rel + 3);
                return Some(MarkupToken::Comment { start: pos, end });
            }
            // CDATA <![CDATA[ ... ]]> in v-pre mode
            if v_pre_mode && source[pos..].starts_with("<![CDATA[") {
                let end = source[pos + 9..]
                    .find("]]>")
                    .map_or(len, |rel| pos + 9 + rel + 3);
                return Some(MarkupToken::Cdata { start: pos, end });
            }
            // Tag <(/?)([A-Za-z][^\s/<>]*)(?:=\s*(?:"[^"]*"|'[^']*'|\{[^}]*\})|[^<>])*>?
            let mut j = pos + 1;
            let closing = if j < len && bytes[j] == b'/' {
                j += 1;
                true
            } else {
                false
            };
            if j < len && bytes[j].is_ascii_alphabetic() {
                let name_start = j;
                j += 1;
                while j < len
                    && !bytes[j].is_ascii_whitespace()
                    && !matches!(bytes[j], b'/' | b'<' | b'>')
                {
                    j += 1;
                }
                let name = &source[name_start..j];
                while j < len {
                    if bytes[j] == b'=' {
                        let eq_pos = j;
                        j += 1;
                        while j < len && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if j < len && matches!(bytes[j], b'"' | b'\'' | b'{') {
                            let close_ch = if bytes[j] == b'{' { b'}' } else { bytes[j] };
                            if let Some(rel) = source[j + 1..].find(close_ch as char) {
                                j = j + 1 + rel + 1;
                                continue;
                            } else {
                                j = eq_pos + 1;
                                continue;
                            }
                        }
                        continue;
                    }
                    if bytes[j] == b'>' {
                        j += 1;
                        break;
                    }
                    if bytes[j] == b'<' {
                        break;
                    }
                    j += 1;
                }
                return Some(MarkupToken::Tag {
                    start: pos,
                    end: j,
                    closing,
                    name,
                    raw: &source[pos..j],
                });
            }
        }
        pos += 1;
    }
    None
}

fn find_closing_tag_insensitive(source: &str, from: usize, name: &str) -> Option<usize> {
    let target = format!("</{}", name);
    source[from..].find(&target).map(|rel| from + rel)
}

fn find_script_end_tag(source: &str, from: usize, case_insensitive: bool) -> Option<(usize, usize)> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = from;
    while i + 8 <= len {
        if bytes[i] == b'<' && bytes[i + 1] == b'/' {
            let word = &source[i + 2..i + 8];
            let matched = if case_insensitive {
                word.eq_ignore_ascii_case("script")
            } else {
                word == "script"
            };
            if matched {
                let after = i + 8;
                let ok = if case_insensitive {
                    after < len && matches!(bytes[after], b'\t' | b'\n' | 0x0c | b'\r' | b' ' | b'>')
                } else {
                    after == len
                        || bytes[after].is_ascii_whitespace()
                        || matches!(bytes[after], b'/' | b'>')
                };
                if ok {
                    return Some((i, after));
                }
            }
        }
        i += 1;
    }
    None
}

fn match_script_end_tail(source: &str, pos: usize) -> bool {
    let bytes = source.as_bytes();
    let mut i = pos;
    while i < bytes.len() && matches!(bytes[i], b'\t' | b'\n' | 0x0c | b'\r' | b' ') {
        i += 1;
    }
    i < bytes.len() && bytes[i] == b'>'
}

fn script_end_offset(source: &str, pos: usize, vue_case_insensitive: bool) -> usize {
    let Some((first_start, first_after)) = find_script_end_tag(source, pos, vue_case_insensitive)
    else {
        return source.len();
    };
    if !source[first_start..].starts_with("</script") {
        return first_start;
    }
    let Some((stray_start, _)) = find_script_end_tag(source, first_after, false) else {
        return first_start;
    };
    if source[first_after..stray_start].contains("<script") {
        return first_start;
    }
    // Recovery scan: skip strings, comments, regex literals, template literals
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = pos;
    while i < len {
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < len { i + 2 } else { len };
            continue;
        }
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let line_start = i;
            let line_end = source[i..].find('\n').map_or(len, |r| i + r);
            let comment = &source[line_start..line_end];
            // Check if a closing `</script...>` appears inside the line comment!
            let mut search = 0;
            while let Some(rel) = comment[search..].find("</script") {
                let tag_abs = line_start + search + rel;
                if match_script_end_tail(source, tag_abs + 8) {
                    return tag_abs;
                }
                search += rel + 8;
            }
            i = line_end;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            while i < len && bytes[i] != q && bytes[i] != b'\n' {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i < len && bytes[i] == q {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'`' {
            if let Some(end) = skip_js_template_literal(source, i) {
                i = end;
                continue;
            } else {
                return first_start;
            }
        }
        if bytes[i] == b'<' && source[i..].starts_with("</script") {
            let after = i + 8;
            if after == len
                || bytes[after].is_ascii_whitespace()
                || matches!(bytes[after], b'/' | b'>')
            {
                return i;
            }
        }
        i += 1;
    }
    first_start
}

fn skip_js_template_literal(source: &str, start: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = start + 1;
    let mut brace_depths: Vec<usize> = Vec::new();
    while i < len {
        if brace_depths.is_empty() {
            if bytes[i] == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if bytes[i] == b'`' {
                return Some(i + 1);
            }
            if bytes[i] == b'$' && i + 1 < len && bytes[i + 1] == b'{' {
                brace_depths.push(1);
                i += 2;
                continue;
            }
            i += 1;
        } else {
            // Inside ${ ... }
            if bytes[i] == b'"' || bytes[i] == b'\'' {
                let q = bytes[i];
                i += 1;
                while i < len && bytes[i] != q && bytes[i] != b'\n' {
                    if bytes[i] == b'\\' && i + 1 < len {
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                if i < len && bytes[i] == q {
                    i += 1;
                }
                continue;
            }
            if bytes[i] == b'`' {
                i = skip_js_template_literal(source, i)?;
                continue;
            }
            if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
                i = source[i..].find('\n').map_or(len, |r| i + r);
                continue;
            }
            if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = if i + 1 < len { i + 2 } else { len };
                continue;
            }
            if bytes[i] == b'{' {
                *brace_depths.last_mut().unwrap() += 1;
                i += 1;
                continue;
            }
            if bytes[i] == b'}' {
                let top = brace_depths.last_mut().unwrap();
                *top -= 1;
                if *top == 0 {
                    brace_depths.pop();
                }
                i += 1;
                continue;
            }
            i += 1;
        }
    }
    None
}

fn markup_end(
    source: &str,
    mut pos: usize,
    template_v_pre: bool,
    literal: Option<&str>,
) -> Option<usize> {
    let target = literal.unwrap_or("template");
    let mut depth: i64 = 1;
    while let Some(item) = next_markup_item(source, pos, literal.is_some()) {
        match item {
            MarkupToken::Comment { end, .. }
            | MarkupToken::Interpolation { end, .. }
            | MarkupToken::Cdata { end, .. } => {
                pos = end;
            }
            MarkupToken::Tag {
                end,
                closing,
                name,
                raw,
                ..
            } => {
                pos = end;
                if raw.ends_with("/>") {
                    continue;
                }
                if template_v_pre && literal.is_none() && !closing && has_v_pre(raw, name) {
                    let lower = name.to_ascii_lowercase();
                    if let Some(sub_end) = markup_end(source, pos, template_v_pre, Some(&lower)) {
                        pos = sub_end;
                    }
                    continue;
                }
                let matches_target = if literal.is_some() {
                    name.eq_ignore_ascii_case(target)
                } else {
                    name == target
                };
                if matches_target {
                    depth += if closing { -1 } else { 1 };
                    if depth == 0 {
                        return Some(pos);
                    }
                } else if !closing
                    && (is_text_element(name)
                        || (!template_v_pre
                            && raw.contains("v-pre")
                            && get_attribute(raw, "v-pre").is_some()))
                {
                    if let Some(close_start) = find_closing_tag_insensitive(source, pos, name) {
                        pos = close_start;
                    } else if is_text_element(name) {
                        // Case-insensitive search for </name in HTML raw text elements
                        let lower_src = source[pos..].to_ascii_lowercase();
                        let needle = format!("</{}", name.to_ascii_lowercase());
                        if let Some(rel) = lower_src.find(&needle) {
                            pos += rel;
                        }
                    }
                }
            }
        }
    }
    None
}

fn find_script_blocks(source: &str, vue_mode: bool) -> Vec<ScriptBlock> {
    let mut blocks = Vec::new();
    let mut pos = 0;
    while let Some(item) = next_markup_item(source, pos, false) {
        match item {
            MarkupToken::Comment { end, .. }
            | MarkupToken::Interpolation { end, .. }
            | MarkupToken::Cdata { end, .. } => {
                pos = end;
            }
            MarkupToken::Tag {
                start,
                end,
                closing,
                name,
                raw,
            } => {
                pos = end;
                if closing || raw.ends_with("/>") {
                    continue;
                }
                if name == "template"
                    && matches!(get_attribute(raw, "lang").as_deref(), None | Some("html"))
                {
                    let literal = if vue_mode && has_v_pre(raw, name) {
                        Some("template")
                    } else {
                        None
                    };
                    if let Some(tend) = markup_end(source, pos, vue_mode, literal) {
                        pos = tend;
                    }
                } else if name == "script" {
                    let code_end = script_end_offset(source, pos, vue_mode);
                    blocks.push(ScriptBlock {
                        tag_start: start,
                        code_start: pos,
                        code_end,
                    });
                    pos = code_end;
                } else {
                    if let Some(close_start) = find_closing_tag_insensitive(source, pos, name) {
                        pos = close_start;
                    }
                }
            }
        }
    }
    blocks
}

// =========================================================================
// Tokenization entrypoints (Vue & Svelte)
// =========================================================================

fn emit_newlines_only(text: &str, result: &mut Vec<Token>) {
    for _ in 0..text.matches('\n').count() {
        result.push(Token::with_kind("\n", TokenKind::Newline));
    }
}

fn tokenize_markup(source: &str, svelte: bool) -> Vec<Token> {
    let blocks = find_script_blocks(source, !svelte);
    let mut result = Vec::new();
    let mut pos = 0;

    for block in blocks {
        if svelte {
            if pos > 0 {
                result.push(Token::new("</script>"));
            }
            emit_svelte_markup_range(source, pos, block.tag_start, &mut result);
        } else {
            emit_newlines_only(&source[pos..block.tag_start], &mut result);
        }

        let tag = &source[block.tag_start..block.code_start];
        result.push(Token::new(tag));
        let lang = script_lang(tag);
        let code = &source[block.code_start..block.code_end];
        let tokenizer: fn(&str) -> Vec<Token> = if matches!(lang.as_str(), "tsx" | "jsx") {
            tokenize_tsx
        } else {
            tokenize_javascript
        };
        result.extend(tokenizer(code));
        pos = block.code_end;
    }

    if svelte {
        if pos > 0 {
            result.push(Token::new("</script>"));
        }
        emit_svelte_markup_range(source, pos, source.len(), &mut result);
    } else {
        emit_newlines_only(&source[pos..], &mut result);
    }
    result
}

// =========================================================================
// Vue analysis (runs each script block via javascript::analyze)
// =========================================================================

pub(crate) fn analyze(
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
    svelte: bool,
) -> Result<(), String> {
    let mut script: Option<(Vec<Token>, String, bool)> = None;
    let mut script_seen = false;
    let mut markup_start = None;
    let mut markup_end_line = 0;

    for token in tokens {
        if token.text.starts_with("<script") {
            if let Some((pending, lang, module)) = script.take() {
                analyze_script(pending, &lang, module, context, svelte)?;
            }
            script_seen = true;
            let lang = script_lang(&token.text);
            let module = is_module_script(&token.text);
            // Emit the tag's newlines so line numbers match exact source lines!
            for _ in 0..token.newline_count() {
                let nl = Token::with_kind("\n", TokenKind::Newline);
                let _ = context.process_token(nl);
            }
            script = Some((Vec::new(), lang, module));
            continue;
        }
        if token.text == "</script>" {
            if let Some((pending, lang, module)) = script.take() {
                analyze_script(pending, &lang, module, context, svelte)?;
            }
            continue;
        }
        if let Some((pending, _, _)) = script.as_mut() {
            pending.push(token);
        } else {
            let code = is_code(&token) && !token.text.trim().is_empty();
            let _ = context.process_token(token);
            if svelte && code {
                markup_start.get_or_insert(context.current_line);
                markup_end_line = context.current_line;
            }
        }
    }
    if let Some((pending, lang, module)) = script.take() {
        analyze_script(pending, &lang, module, context, svelte)?;
    }
    if svelte && !script_seen {
        if let Some(start) = markup_start {
            add_markup_component(context, start, markup_end_line);
        }
    }
    Ok(())
}

fn add_markup_component(context: &mut AnalysisContext, start_line: i64, end_line: i64) {
    let metrics = context.current_function.clone();
    if metrics.token_count <= 1 {
        return;
    }
    let mut component = FunctionInfo::new(
        "(component)",
        context.fileinfo.filename.clone(),
        start_line,
    );
    component.nloc = (metrics.nloc - 1).max(0);
    component.token_count = metrics.token_count - 1;
    component.cyclomatic_complexity = metrics.cyclomatic_complexity;
    component.end_line = end_line;
    context.fileinfo.function_list.push(component);
}

fn analyze_script(
    tokens: Vec<Token>,
    lang: &str,
    module: bool,
    context: &mut AnalysisContext,
    svelte: bool,
) -> Result<(), String> {
    let first_function = context.fileinfo.function_list.len();
    let component_tokens = (svelte && !module).then(|| component_token_count(&tokens));
    let start_line = context.current_line;
    let (component_start, component_end) = component_bounds(&tokens, start_line);
    let script_name = match lang {
        "ts" | "typescript" => "script.ts",
        "tsx" => "script.tsx",
        "jsx" => "script.jsx",
        _ => "script.js",
    };
    javascript::analyze(script_name, tokens, context)?;
    if let Some(token_count) = component_tokens {
        add_component(
            context,
            first_function,
            token_count,
            component_start,
            component_end,
        );
    }
    Ok(())
}

fn component_token_count(tokens: &[Token]) -> usize {
    let mut count = 0;
    for token in tokens {
        if !is_code(token) || token.text.trim().is_empty() {
            continue;
        }
        count += 1;
        if token.text == "(" {
            break;
        }
    }
    count
}

fn component_bounds(tokens: &[Token], start_line: i64) -> (i64, i64) {
    let mut line = start_line;
    let mut first = None;
    let mut last = start_line;
    for token in tokens {
        if is_code(token) && !token.text.trim().is_empty() {
            first.get_or_insert(line);
            last = line;
        }
        line += token.newline_count();
    }
    (first.unwrap_or(start_line), last)
}

fn add_component(
    context: &mut AnalysisContext,
    first_function: usize,
    token_count: usize,
    fallback_start: i64,
    fallback_end: i64,
) {
    if token_count == 0 {
        return;
    }
    let functions = &context.fileinfo.function_list[first_function..];
    let (start_line, end_line) = match (functions.first(), functions.last()) {
        (Some(first), Some(last)) => (first.start_line, last.end_line),
        _ => (fallback_start, fallback_end),
    };
    let mut component = FunctionInfo::new(
        "(component)",
        context.fileinfo.filename.clone(),
        start_line,
    );
    component.nloc = 1;
    component.token_count = token_count as i64;
    component.end_line = end_line;
    context.fileinfo.function_list.push(component);
}

// =========================================================================
// Svelte _MarkupTokens scanner (exact mirror of svelte.py)
// =========================================================================

struct SvelteMarkupScanner<'a> {
    source: &'a str,
    end: usize,
    line_pos: usize,
    blocks: Vec<&'static str>,
    tail: Vec<Token>,
    out: &'a mut Vec<Token>,
}

impl<'a> SvelteMarkupScanner<'a> {
    fn new(source: &'a str, start: usize, end: usize, out: &'a mut Vec<Token>) -> Self {
        Self {
            source,
            end,
            line_pos: start,
            blocks: Vec::new(),
            tail: Vec::new(),
            out,
        }
    }

    fn emit_newlines_to(&mut self, pos: usize) {
        if pos > self.line_pos {
            let count = self.source[self.line_pos..pos].matches('\n').count();
            for _ in 0..count {
                self.out.push(Token::with_kind("\n", TokenKind::Newline));
            }
            self.line_pos = pos;
        }
    }

    fn run(mut self, start: usize) {
        let bytes = self.source.as_bytes();
        let mut pos = start;
        while pos < self.end {
            // Find next `<!--`, `<(/?)[A-Za-z][^\s/>{]*`, or `{`
            let b = bytes[pos];
            if b == b'<' {
                if self.source[pos..self.end].starts_with("<!--") {
                    let close = self.source[pos + 4..self.end]
                        .find("-->")
                        .map_or(self.end, |rel| pos + 4 + rel + 3);
                    pos = close;
                    continue;
                }
                let mut j = pos + 1;
                let closing = if j < self.end && bytes[j] == b'/' {
                    j += 1;
                    true
                } else {
                    false
                };
                if j < self.end && bytes[j].is_ascii_alphabetic() {
                    let name_start = j;
                    j += 1;
                    while j < self.end
                        && !bytes[j].is_ascii_whitespace()
                        && !matches!(bytes[j], b'/' | b'>' | b'{')
                    {
                        j += 1;
                    }
                    let name = &self.source[name_start..j];
                    if closing {
                        pos = self.source[j..self.end]
                            .find('>')
                            .map_or(self.end, |rel| j + rel + 1);
                    } else {
                        pos = self.read_start_tag(j);
                        let self_closing =
                            pos >= 2 && &self.source[pos - 2..pos] == "/>";
                        if !self_closing && matches!(name, "script" | "style") {
                            let needle = format!("</{name}");
                            let mut search = pos;
                            let mut found_close = None;
                            while let Some(rel) = self.source[search..self.end].find(&needle) {
                                let abs = search + rel;
                                let mut k = abs + needle.len();
                                while k < self.end && bytes[k].is_ascii_whitespace() {
                                    k += 1;
                                }
                                if k < self.end && bytes[k] == b'>' {
                                    found_close = Some(abs);
                                    break;
                                }
                                search = abs + needle.len();
                            }
                            pos = found_close.unwrap_or(self.end);
                        }
                    }
                    continue;
                }
            } else if b == b'{' {
                pos = self.read_brace_tag(pos + 1, false);
                continue;
            }
            pos += 1;
        }
        self.emit_newlines_to(self.end);
        for block in self.blocks.iter().rev() {
            if *block != "key" {
                self.out.push(Token::new("}"));
            }
        }
    }

    fn read_start_tag(&mut self, mut pos: usize) -> usize {
        let bytes = self.source.as_bytes();
        while pos < self.end {
            let b = bytes[pos];
            if b == b'>' {
                return pos + 1;
            }
            if b == b'{' {
                pos = self.read_brace_tag(pos + 1, true);
                continue;
            }
            if b == b'=' {
                let mut j = pos + 1;
                while j < self.end && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < self.end && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    pos = j + 1;
                    while pos < self.end {
                        if bytes[pos] == quote {
                            pos += 1;
                            break;
                        }
                        if bytes[pos] == b'{' {
                            pos = self.read_brace_tag(pos + 1, true);
                            continue;
                        }
                        pos += 1;
                    }
                    continue;
                }
            }
            pos += 1;
        }
        self.end
    }

    fn read_brace_tag(&mut self, pos: usize, in_start_tag: bool) -> usize {
        let head = match_svelte_tag_head(self.source, pos, self.end);
        let head = if in_start_tag && head.as_ref().is_some_and(|(sigil, _, _)| *sigil != b'@') {
            None
        } else {
            head
        };
        let expr_start = head.as_ref().map_or(pos, |(_, _, he)| *he);
        let Some(close) = find_svelte_code_end(self.source, expr_start, self.end) else {
            return self.end;
        };
        self.emit_newlines_to(pos);
        self.tail.clear();

        if let Some((sigil, word, head_end)) = head {
            let kind = format!("{}{word}", sigil as char);
            self.emit_block_tag(&kind, head_end, close);
        } else {
            self.emit_statement(pos, close);
        }
        let tail = std::mem::take(&mut self.tail);
        self.out.extend(tail);
        close + 1
    }

    fn extract_code(&mut self, pos: usize, close: usize) -> Vec<Token> {
        let newlines = if pos > self.line_pos {
            self.source[self.line_pos..pos].matches('\n').count()
        } else {
            0
        };
        self.line_pos = close;
        let raw = tokenize_javascript(&self.source[pos..close]);
        let balanced = balance_tokens(raw);
        let mut last = balanced.len();
        while last > 0 {
            let tok = &balanced[last - 1];
            if tok.is_whitespace() || tok.is_newline() || tok.is_comment() {
                last -= 1;
            } else {
                break;
            }
        }
        self.tail = balanced[last..].to_vec();
        let mut tokens = Vec::with_capacity(newlines + last);
        for _ in 0..newlines {
            tokens.push(Token::with_kind("\n", TokenKind::Newline));
        }
        tokens.extend(balanced.into_iter().take(last));
        tokens
    }

    fn emit_head(&mut self, before: &[&str], pos: usize, close: usize, after: &[&str]) {
        for tok in before {
            self.out.push(Token::new(*tok));
        }
        let code = self.extract_code(pos, close);
        self.out.extend(code);
        for tok in after {
            self.out.push(Token::new(*tok));
        }
    }

    fn emit_statement(&mut self, pos: usize, close: usize) {
        let code = self.extract_code(pos, close);
        self.emit_ended(code, true);
    }

    fn emit_ended(&mut self, tokens: Vec<Token>, grouped: bool) {
        let code_tokens: Vec<&Token> = tokens
            .iter()
            .filter(|t| !t.is_whitespace() && !t.is_newline())
            .collect();
        if code_tokens.is_empty() {
            self.out.extend(tokens);
            return;
        }
        let needs_group = grouped
            && (code_tokens[0].text == "{"
                || split_at_last_code(&code_tokens, &[","]).is_some());
        if needs_group {
            self.out.push(Token::new("("));
            self.out.extend(tokens);
            self.out.push(Token::new(")"));
            self.out.push(Token::new(";"));
        } else {
            self.out.extend(tokens);
            self.out.push(Token::new(";"));
        }
    }

    fn emit_catch(&mut self, tokens: Vec<Token>) {
        self.out.push(Token::new("}"));
        self.out.push(Token::new("catch"));
        let has_code = tokens
            .iter()
            .any(|t| !t.is_whitespace() && !t.is_newline());
        if has_code {
            self.out.push(Token::new("("));
            self.out.extend(tokens);
            self.out.push(Token::new(")"));
        } else {
            self.out.extend(tokens);
        }
        self.out.push(Token::new("{"));
    }

    fn emit_block_tag(&mut self, kind: &str, pos: usize, close: usize) {
        let top = self.blocks.last().copied();
        match kind {
            "#if" => {
                self.blocks.push("if");
                self.emit_head(&["if", "("], pos, close, &[")", "{"]);
            }
            "#each" => {
                self.blocks.push("each");
                let mut tokens = self.extract_code(pos, close);
                if let Some(sep) = split_at_last_tokens(&tokens, &["as"]) {
                    tokens[sep] = Token::new(";");
                }
                self.out.push(Token::new("for"));
                self.out.push(Token::new("("));
                self.out.extend(tokens);
                self.out.push(Token::new(")"));
                self.out.push(Token::new("{"));
            }
            "#await" => {
                self.blocks.push("await");
                let tokens = self.extract_code(pos, close);
                self.out.push(Token::new("try"));
                self.out.push(Token::new("{"));
                if let Some(sep) = split_at_last_tokens(&tokens, &["then", "catch"]) {
                    let kw = tokens[sep].text.clone();
                    let left = tokens[..sep].to_vec();
                    let right = tokens[sep + 1..].to_vec();
                    self.emit_ended(left, true);
                    if kw == "then" {
                        self.emit_ended(right, true);
                    } else {
                        self.emit_catch(right);
                    }
                } else {
                    self.emit_ended(tokens, true);
                }
            }
            "#key" => {
                self.blocks.push("key");
                self.emit_statement(pos, close);
            }
            "#snippet" => {
                self.blocks.push("snippet");
                self.emit_head(&["function"], pos, close, &["{"]);
            }
            ":else" if matches!(top, Some("if" | "each")) => {
                self.emit_head(&["}", "else", "{"], pos, close, &[]);
            }
            ":elseif" if top == Some("if") => {
                self.emit_head(&["}", "else", "if", "("], pos, close, &[")", "{"]);
            }
            ":then" if top == Some("await") => {
                self.emit_statement(pos, close);
            }
            ":catch" if top == Some("await") => {
                let tokens = self.extract_code(pos, close);
                self.emit_catch(tokens);
            }
            "@const" => {
                self.out.push(Token::new("const"));
                let tokens = self.extract_code(pos, close);
                self.emit_ended(tokens, false);
            }
            "@html" | "@render" | "@debug" | "@attach" => {
                self.emit_statement(pos, close);
            }
            _ => {
                if let Some(target) = kind.strip_prefix('/') {
                    if self.blocks.iter().any(|b| *b == target) {
                        while let Some(block) = self.blocks.pop() {
                            if block != "key" {
                                self.out.push(Token::new("}"));
                            }
                            if block == target {
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
}

fn emit_svelte_markup_range(source: &str, start: usize, end: usize, out: &mut Vec<Token>) {
    if start >= end {
        return;
    }
    SvelteMarkupScanner::new(source, start, end, out).run(start);
}

fn match_svelte_tag_head(source: &str, pos: usize, end: usize) -> Option<(u8, String, usize)> {
    // \s*([#:@]|/(?![/*]))(else\s+if\b|[\w$]*)
    let bytes = source.as_bytes();
    let mut i = pos;
    while i < end && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= end {
        return None;
    }
    let sigil = bytes[i];
    if !matches!(sigil, b'#' | b':' | b'@' | b'/') {
        return None;
    }
    if sigil == b'/' && i + 1 < end && matches!(bytes[i + 1], b'/' | b'*') {
        return None;
    }
    i += 1;
    // Check `else\s+if\b`
    if source[i..end].starts_with("else") {
        let mut j = i + 4;
        let ws_start = j;
        while j < end && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j > ws_start && source[j..end].starts_with("if") {
            let after_if = j + 2;
            let boundary = after_if >= end
                || !source[after_if..end]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_');
            if boundary {
                return Some((sigil, "elseif".to_owned(), after_if));
            }
        }
    }
    let wstart = i;
    while i < end {
        if let Some(ch) = source[i..end].chars().next() {
            if ch.is_alphanumeric() || matches!(ch, '_' | '$') {
                i += ch.len_utf8();
                continue;
            }
        }
        break;
    }
    Some((sigil, source[wstart..i].to_owned(), i))
}

fn balance_tokens(tokens: Vec<Token>) -> Vec<Token> {
    let mut depth: i64 = 0;
    for tok in &tokens {
        match tok.text.as_str() {
            "(" | "[" | "{" | "${" => depth += 1,
            ")" | "]" | "}" => {
                depth -= 1;
                if depth < 0 {
                    break;
                }
            }
            _ => {}
        }
    }
    if depth == 0 {
        tokens
    } else {
        tokens.into_iter().filter(|t| t.is_newline()).collect()
    }
}

fn split_at_last_tokens(tokens: &[Token], words: &[&str]) -> Option<usize> {
    let mut depth: i64 = 0;
    let mut found = None;
    let mut previous: Option<&str> = None;
    for (idx, tok) in tokens.iter().enumerate() {
        match tok.text.as_str() {
            "(" | "[" | "{" | "${" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            t if depth == 0
                && words.contains(&t)
                && !matches!(previous, Some("." | "?.")) =>
            {
                found = Some(idx);
            }
            _ => {}
        }
        if !tok.is_whitespace() && !tok.is_newline() {
            previous = Some(tok.text.as_str());
        }
    }
    found
}

fn split_at_last_code(tokens: &[&Token], words: &[&str]) -> Option<usize> {
    let mut depth: i64 = 0;
    let mut found = None;
    let mut previous: Option<&str> = None;
    for (idx, tok) in tokens.iter().enumerate() {
        match tok.text.as_str() {
            "(" | "[" | "{" | "${" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            t if depth == 0
                && words.contains(&t)
                && !matches!(previous, Some("." | "?.")) =>
            {
                found = Some(idx);
            }
            _ => {}
        }
        previous = Some(tok.text.as_str());
    }
    found
}

// =========================================================================
// Exact JS-aware balanced `}` finder for Svelte `{...}` expressions
// =========================================================================

fn find_svelte_code_end(source: &str, start: usize, end: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut i = start;
    let mut brace_depth: usize = 0;
    let mut template_stack: Vec<usize> = Vec::new();
    let mut regex_allowed = true;
    let mut prev_word: Option<&str> = None;
    let mut prev_was_dot = false;
    let mut dot_after_number = false;
    let mut paren_stack: Vec<bool> = Vec::new(); // true if `(` opened a condition like if/while/for/with

    while i < end {
        if let Some(&tdepth) = template_stack.last() {
            if brace_depth == tdepth {
                // Scanning inside a template literal string part
                if bytes[i] == b'\\' && i + 1 < end {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'`' {
                    template_stack.pop();
                    regex_allowed = false;
                    prev_word = None;
                    prev_was_dot = false;
                    dot_after_number = false;
                    i += 1;
                    continue;
                }
                if bytes[i] == b'$' && i + 1 < end && bytes[i + 1] == b'{' {
                    brace_depth += 1;
                    regex_allowed = true;
                    prev_word = None;
                    prev_was_dot = false;
                    dot_after_number = false;
                    i += 2;
                    continue;
                }
                i += 1;
                continue;
            }
        }

        let ch = source[i..end].chars().next().unwrap();
        if ch.is_whitespace() || matches!(ch, '\u{2028}' | '\u{2029}' | '\u{feff}') {
            if matches!(ch, '\r' | '\n' | '\u{2028}' | '\u{2029}') && dot_after_number {
                prev_was_dot = false;
                dot_after_number = false;
            }
            i += ch.len_utf8();
            continue;
        }
        let b = bytes[i];
        // Line comment // (ends at \r, \n, U+2028, or U+2029)
        if b == b'/' && i + 1 < end && bytes[i + 1] == b'/' {
            i = source[i..end]
                .find(['\r', '\n', '\u{2028}', '\u{2029}'])
                .map_or(end, |r| i + r);
            continue;
        }
        // Block comment /* ... */ (unclosed comment does not swallow following tags)
        if b == b'/' && i + 1 < end && bytes[i + 1] == b'*' {
            if let Some(rel) = source[i + 2..end].find("*/") {
                i = i + 2 + rel + 2;
            } else {
                i += 2;
            }
            continue;
        }
        // Strings (unclosed string on a line does not swallow following tags)
        if b == b'"' || b == b'\'' {
            let q = b;
            let quote_start = i;
            let mut j = i + 1;
            let mut closed = false;
            while j < end {
                if bytes[j] == b'\\' && j + 1 < end {
                    if bytes[j + 1] == b'\r' && j + 2 < end && bytes[j + 2] == b'\n' {
                        j += 3;
                    } else {
                        j += 2;
                    }
                    continue;
                }
                if bytes[j] == q {
                    j += 1;
                    closed = true;
                    break;
                }
                if matches!(bytes[j], b'\r' | b'\n') {
                    break;
                }
                j += 1;
            }
            if closed {
                i = j;
                regex_allowed = false;
                prev_word = None;
                prev_was_dot = false;
                dot_after_number = false;
            } else {
                i = quote_start + 1;
            }
            continue;
        }
        // Template literal start (cap nesting to mirror Python RecursionError recovery)
        if b == b'`' {
            if template_stack.len() >= 100 {
                return None;
            }
            template_stack.push(brace_depth);
            prev_was_dot = false;
            dot_after_number = false;
            i += 1;
            continue;
        }
        // Regex literal vs division
        if b == b'/' && regex_allowed {
            if let Some(rend) = scan_js_regex_end(source, i, end) {
                i = rend;
                regex_allowed = false;
                prev_word = None;
                prev_was_dot = false;
                dot_after_number = false;
                continue;
            }
        }
        if b == b'{' {
            brace_depth += 1;
            regex_allowed = true;
            prev_word = None;
            prev_was_dot = false;
            dot_after_number = false;
            i += 1;
            continue;
        }
        if b == b'}' {
            if brace_depth == 0 {
                return Some(i);
            }
            brace_depth -= 1;
            if template_stack.last().copied() != Some(brace_depth) {
                regex_allowed = true;
                prev_word = None;
            }
            prev_was_dot = false;
            dot_after_number = false;
            i += 1;
            continue;
        }
        if b == b'(' {
            let is_ctrl = matches!(prev_word, Some("if" | "while" | "for" | "with"));
            paren_stack.push(is_ctrl);
            regex_allowed = true;
            prev_word = None;
            prev_was_dot = false;
            dot_after_number = false;
            i += 1;
            continue;
        }
        if b == b')' {
            let is_ctrl = paren_stack.pop().unwrap_or(false);
            regex_allowed = is_ctrl;
            prev_word = None;
            prev_was_dot = false;
            dot_after_number = false;
            i += 1;
            continue;
        }
        if b == b']' {
            regex_allowed = false;
            prev_word = None;
            prev_was_dot = false;
            dot_after_number = false;
            i += 1;
            continue;
        }
        // Arrow `=>` permits regex after it
        if b == b'=' && i + 1 < end && bytes[i + 1] == b'>' {
            regex_allowed = true;
            prev_word = None;
            prev_was_dot = false;
            dot_after_number = false;
            i += 2;
            continue;
        }
        // Optional chaining `?.` (unless followed by digit) or dot `.`
        if b == b'.' || (b == b'?' && i + 1 < end && bytes[i + 1] == b'.' && !bytes.get(i + 2).is_some_and(u8::is_ascii_digit)) {
            let step = if b == b'?' { 2 } else { 1 };
            regex_allowed = false;
            prev_word = None;
            prev_was_dot = true;
            dot_after_number = false;
            i += step;
            continue;
        }
        // Postfix ++ / --
        if (b == b'+' && i + 1 < end && bytes[i + 1] == b'+')
            || (b == b'-' && i + 1 < end && bytes[i + 1] == b'-')
        {
            prev_word = None;
            prev_was_dot = false;
            dot_after_number = false;
            i += 2;
            continue;
        }
        // Numbers (including trailing dot like `1.`)
        if b.is_ascii_digit() {
            let nstart = i;
            i += 1;
            while i < end && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if i < end && bytes[i] == b'.' {
                i += 1;
                if i < end && bytes[i].is_ascii_digit() {
                    while i < end && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                        i += 1;
                    }
                    prev_was_dot = false;
                    dot_after_number = false;
                } else {
                    // Trailing dot like `1.` — member access on same line, ends number at newline
                    let _ = nstart;
                    prev_was_dot = true;
                    dot_after_number = true;
                }
            } else {
                prev_was_dot = false;
                dot_after_number = false;
            }
            regex_allowed = false;
            prev_word = None;
            continue;
        }
        // Identifiers & keywords
        if ch.is_alphabetic() || matches!(ch, '_' | '$') {
            let wstart = i;
            i += ch.len_utf8();
            while i < end {
                let c = source[i..end].chars().next().unwrap();
                if c.is_alphanumeric() || matches!(c, '_' | '$') {
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
            let word = &source[wstart..i];
            regex_allowed = !prev_was_dot
                && matches!(
                    word,
                    "return"
                        | "throw"
                        | "case"
                        | "in"
                        | "of"
                        | "instanceof"
                        | "typeof"
                        | "void"
                        | "delete"
                        | "new"
                        | "yield"
                        | "await"
                        | "else"
                        | "do"
                );
            prev_word = if prev_was_dot { None } else { Some(word) };
            prev_was_dot = false;
            dot_after_number = false;
            continue;
        }
        // Only expression punctuation permits regex after it (`<` in Svelte markup does not!).
        regex_allowed = matches!(
            b,
            b'=' | b',' | b'[' | b'?' | b':' | b'!' | b'&' | b'|' | b';' | b'+' | b'-' | b'*'
                | b'/' | b'%' | b'~' | b'^'
        );
        prev_word = None;
        prev_was_dot = false;
        dot_after_number = false;
        i += ch.len_utf8();
    }
    None
}

fn scan_js_regex_end(source: &str, start: usize, end: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut i = start + 1;
    let mut in_class = false;
    while i < end {
        let b = bytes[i];
        if matches!(b, b'\r' | b'\n') {
            return None;
        }
        if b == b'\\' && i + 1 < end && !matches!(bytes[i + 1], b'\r' | b'\n') {
            i += 2;
            continue;
        }
        if in_class {
            if b == b']' {
                in_class = false;
            }
            i += 1;
            continue;
        }
        if b == b'[' {
            in_class = true;
            i += 1;
            continue;
        }
        if b == b'/' {
            i += 1;
            while i < end && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            return Some(i);
        }
        i += 1;
    }
    None
}
