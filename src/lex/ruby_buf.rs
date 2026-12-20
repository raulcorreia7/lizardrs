//! Zero-per-token-`String`-allocation Ruby tokenizer backed by reusable 16-byte `Copy` `TokenBuf`.

use crate::core::token_meta::TokenKind;
use crate::lex::buf::{FLAG_ADJACENT, FLAG_MEMBER_NAME, FLAG_SPACE_BEFORE, LexToken, TokenBuf};
use crate::lex::ruby::{
    ruby_append_regex, ruby_documentation_end, ruby_heredoc_ranges, ruby_interpolation_marker,
    ruby_percent_literal_end, ruby_unbalanced_interpolation,
};
use crate::lex::scan::{count_newlines, find_byte};
use crate::lex::types::{is_identifier_continue, is_identifier_start, regex_end};

/// Tokenizes Ruby `source` directly into reusable `buf` with zero heap `String` allocations
/// per token (only rare synthetic merges/interpolations append into `buf.pool`).
pub fn tokenize_ruby_into_buf(source: &str, buf: &mut TokenBuf) {
    buf.clear();
    let bytes = source.as_bytes();
    let len = bytes.len();
    buf.tokens.reserve(len / 4);

    let has_interp = source.contains("#{");
    let heredocs = if ruby_append_regex(source) {
        ruby_heredoc_ranges(source, false)
    } else {
        Vec::new()
    };

    let mut interp_stack: Vec<bool> = Vec::new();
    let mut resume_dquote = false;
    let mut pos = 0_usize;
    let mut prev_ws = false;
    let mut adjacent = false;

    while pos < len {
        let rest = &source[pos..];
        if resume_dquote {
            resume_dquote = false;
            pos += scan_dquote_continuation_buf(rest, buf, &mut interp_stack);
            prev_ws = false;
            adjacent = true;
            continue;
        }

        let b = bytes[pos];

        if (b == b'=' || b == b'_')
            && let Some(end) = ruby_documentation_end(source, pos, true)
        {
            let nl = count_newlines(&bytes[pos..end]);
            for _ in 0..nl {
                buf.tokens
                    .push(LexToken::from_source(pos, 1, TokenKind::Newline));
            }
            pos = end;
            prev_ws = true;
            adjacent = false;
            continue;
        }

        if b == b'\n' {
            buf.tokens
                .push(LexToken::from_source(pos, 1, TokenKind::Newline));
            pos += 1;
            prev_ws = true;
            adjacent = false;
            continue;
        }
        if b == b'\r' {
            let width = if pos + 1 < len && bytes[pos + 1] == b'\n' {
                2
            } else {
                1
            };
            buf.tokens
                .push(LexToken::from_source(pos, 1, TokenKind::Newline));
            pos += width;
            prev_ws = true;
            adjacent = false;
            continue;
        }
        if b == b' ' || b == b'\t' || b == 0x0b || b == 0x0c {
            pos += 1;
            while pos < len && matches!(bytes[pos], b' ' | b'\t' | 0x0b | 0x0c) {
                pos += 1;
            }
            prev_ws = true;
            adjacent = false;
            continue;
        }

        if b == b'#' {
            let end = find_byte(bytes, b'\n', pos + 1).unwrap_or(len);
            let mut tok = LexToken::from_source(pos, end - pos, TokenKind::Comment);
            if prev_ws {
                tok.set_flag(FLAG_SPACE_BEFORE, true);
            }
            buf.tokens.push(tok);
            pos = end;
            prev_ws = false;
            adjacent = false;
            continue;
        }

        if b == b'%'
            && let Some(end) = ruby_percent_literal_end(source, pos)
        {
            push_code_span(buf, pos, end - pos, prev_ws, adjacent);
            pos = end;
            prev_ws = false;
            adjacent = true;
            continue;
        }

        if b == b'/' {
            let in_heredoc = heredocs.iter().any(|&(s, e)| pos >= s && pos < e);
            if !in_heredoc
                && ruby_regex_allowed_buf(buf, source)
                && let Some(end) = regex_end(rest)
            {
                if !ruby_unbalanced_interpolation(&rest[..end]) {
                    let mut tok = LexToken::from_source(pos, end, TokenKind::Regex);
                    if prev_ws {
                        tok.set_flag(FLAG_SPACE_BEFORE, true);
                    }
                    if adjacent {
                        tok.set_flag(FLAG_ADJACENT, true);
                    }
                    buf.tokens.push(tok);
                    pos += end;
                    prev_ws = false;
                    adjacent = true;
                    continue;
                }
                push_code_span(buf, pos, 1, prev_ws, adjacent);
                pos += 1;
                prev_ws = false;
                adjacent = true;
                continue;
            }
        }

        if (b == b'"' || b == b'\'')
            && let Some(body) = delimited_body_end(&rest[1..], b)
        {
            let end = 1 + body;
            if has_interp
                && b == b'"'
                && let Some(marker) = ruby_interpolation_marker(&rest[..end], 0)
            {
                let start_pool = buf.pool.len();
                buf.pool.push_str(&rest[..marker]);
                buf.pool.push('"');
                let mut prefix = LexToken::from_pool(start_pool, marker + 1, TokenKind::Code);
                if prev_ws {
                    prefix.set_flag(FLAG_SPACE_BEFORE, true);
                }
                if adjacent {
                    prefix.set_flag(FLAG_ADJACENT, true);
                }
                buf.tokens.push(prefix);
                let mut interp_open = buf.intern("${", TokenKind::Code);
                interp_open.set_flag(FLAG_ADJACENT, true);
                buf.tokens.push(interp_open);
                interp_stack.push(true);
                pos += marker + 2;
                prev_ws = false;
                adjacent = true;
                continue;
            }
            push_code_span(buf, pos, end, prev_ws, adjacent);
            pos += end;
            prev_ws = false;
            adjacent = true;
            continue;
        }

        if b.is_ascii_digit() {
            let mut end = pos + 1;
            while end < len
                && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'_' | b'\''))
            {
                end += 1;
            }
            if end < len && bytes[end] >= 0x80 {
                while let Some(ch) = source[end..].chars().next() {
                    if ch.is_alphanumeric() || matches!(ch, '_' | '\'') {
                        end += ch.len_utf8();
                    } else {
                        break;
                    }
                }
            }
            push_code_span(buf, pos, end - pos, prev_ws, adjacent);
            pos = end;
            prev_ws = false;
            adjacent = true;
            continue;
        }

        if b.is_ascii_alphabetic() || matches!(b, b'_' | b'$') {
            let mut end = pos + 1;
            while end < len
                && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'_' | b'$'))
            {
                end += 1;
            }
            if end < len && bytes[end] >= 0x80 {
                while let Some(ch) = source[end..].chars().next() {
                    if is_identifier_continue(ch) {
                        end += ch.len_utf8();
                    } else {
                        break;
                    }
                }
            }
            push_code_span(buf, pos, end - pos, prev_ws, adjacent);
            pos = end;
            prev_ws = false;
            adjacent = true;
            continue;
        }

        if b >= 0x80 {
            let ch = rest.chars().next().expect("nonempty remainder");
            if ch.is_whitespace() {
                pos += ch.len_utf8();
                prev_ws = true;
                adjacent = false;
                continue;
            }
            if is_identifier_start(ch) {
                let mut end = pos + ch.len_utf8();
                while let Some(next) = source[end..].chars().next() {
                    if is_identifier_continue(next) {
                        end += next.len_utf8();
                    } else {
                        break;
                    }
                }
                push_code_span(buf, pos, end - pos, prev_ws, adjacent);
                pos = end;
                prev_ws = false;
                adjacent = true;
                continue;
            }
            let w = ch.len_utf8();
            push_code_span(buf, pos, w, prev_ws, adjacent);
            pos += w;
            prev_ws = false;
            adjacent = true;
            continue;
        }

        let op_len = ruby_operator_len(bytes, pos);
        push_code_span(buf, pos, op_len, prev_ws, adjacent);
        if has_interp && op_len == 1 {
            if b == b'{' {
                interp_stack.push(false);
            } else if b == b'}' && interp_stack.pop() == Some(true) {
                resume_dquote = true;
            }
        }
        pos += op_len;
        prev_ws = false;
        adjacent = true;
    }

    finish_ruby_buf(source, buf);
}

#[inline]
fn push_code_span(buf: &mut TokenBuf, start: usize, len: usize, prev_ws: bool, adjacent: bool) {
    let mut tok = LexToken::from_source(start, len, TokenKind::Code);
    if prev_ws {
        tok.set_flag(FLAG_SPACE_BEFORE, true);
    }
    if adjacent {
        tok.set_flag(FLAG_ADJACENT, true);
    }
    buf.tokens.push(tok);
}

fn delimited_body_end(rest: &str, delim: u8) -> Option<usize> {
    let bytes = rest.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        if b == b'\\' {
            i += 1;
            if i < len {
                if bytes[i] < 0x80 {
                    i += 1;
                } else {
                    i += rest[i..].chars().next().expect("nonempty").len_utf8();
                }
            }
            continue;
        }
        if b == delim {
            return Some(i + 1);
        }
        if b < 0x80 {
            i += 1;
        } else {
            i += rest[i..].chars().next().expect("nonempty").len_utf8();
        }
    }
    None
}

fn scan_dquote_continuation_buf(
    rest: &str,
    buf: &mut TokenBuf,
    interp_stack: &mut Vec<bool>,
) -> usize {
    let Some(rel_end) = delimited_body_end(rest, b'"') else {
        let tok = buf.intern("\"", TokenKind::Code);
        buf.tokens.push(tok);
        return 0;
    };
    let slice = &rest[..rel_end];
    if let Some(marker) = ruby_interpolation_marker(slice, 0) {
        let start_pool = buf.pool.len();
        buf.pool.push('"');
        buf.pool.push_str(&slice[..marker]);
        buf.pool.push('"');
        buf.tokens
            .push(LexToken::from_pool(start_pool, marker + 2, TokenKind::Code));
        let mut interp_open = buf.intern("${", TokenKind::Code);
        interp_open.set_flag(FLAG_ADJACENT, true);
        buf.tokens.push(interp_open);
        interp_stack.push(true);
        return marker + 2;
    }
    let start_pool = buf.pool.len();
    buf.pool.push('"');
    buf.pool.push_str(slice);
    buf.tokens.push(LexToken::from_pool(
        start_pool,
        rel_end + 1,
        TokenKind::Code,
    ));
    rel_end
}

#[inline]
fn ruby_operator_len(bytes: &[u8], i: usize) -> usize {
    let len = bytes.len();
    let b = bytes[i];
    if i + 1 >= len {
        return 1;
    }
    let n1 = bytes[i + 1];
    let n2 = bytes.get(i + 2).copied().unwrap_or(0);
    match b {
        b'<' => match n1 {
            b'<' if n2 == b'=' => 3,
            b'=' => 2,
            _ => 1,
        },
        b'>' => match n1 {
            b'>' if n2 == b'=' => 3,
            b'=' => 2,
            _ => 1,
        },
        b'=' => match n1 {
            b'=' if n2 == b'=' => 3,
            b'=' | b'>' => 2,
            _ => 1,
        },
        b'!' => match n1 {
            b'=' if n2 == b'=' => 3,
            b'=' => 2,
            _ => 1,
        },
        b'.' => match n1 {
            b'.' if n2 == b'.' => 3,
            b'.' => 2,
            _ => 1,
        },
        b'?' => match n1 {
            b'?' if n2 == b'=' => 3,
            b'?' => 2,
            b'.' if !n2.is_ascii_digit() => 2,
            _ => 1,
        },
        b'|' if matches!(n1, b'|' | b'=') => 2,
        b'&' if matches!(n1, b'&' | b'=') => 2,
        b'-' if matches!(n1, b'>' | b'-' | b'=') => 2,
        b'+' if matches!(n1, b'+' | b'=') => 2,
        b'*' if matches!(n1, b'*' | b'=') => 2,
        b'/' | b'^' if n1 == b'=' => 2,
        b':' if matches!(n1, b':' | b'=') => 2,
        _ => 1,
    }
}

fn ruby_regex_allowed_buf(buf: &TokenBuf, source: &str) -> bool {
    let Some(prev_idx) = prev_code_buf(&buf.tokens, buf.tokens.len()) else {
        return true;
    };
    let prev = buf.tokens[prev_idx];
    let prev_text = buf.text(source, prev);
    let prev_prev = prev_code_buf(&buf.tokens, prev_idx);
    if prev_text.starts_with('#') && prev_text.len() > 1 {
        return false;
    }
    if prev_text == "<"
        && prev_prev.is_some_and(|pp| buf.text(source, buf.tokens[pp]) == "<")
        && ruby_method_append_buf(buf, source, prev_prev.expect("Ruby shift"))
    {
        return false;
    }
    if prev_prev.is_some_and(|pp| buf.text(source, buf.tokens[pp]) == "/") {
        return false;
    }
    if prev.kind == TokenKind::Regex
        || prev_text.starts_with('"')
        || prev_text.starts_with('\'')
        || prev_text.starts_with('`')
        || prev_text.as_bytes().first().is_some_and(u8::is_ascii_digit)
        || (prev_text.starts_with('.')
            && prev_text.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
    {
        return false;
    }
    if matches!(prev_text, ")" | "]" | "}" | "++" | "--" | "." | "?.") {
        return false;
    }
    if prev_prev.is_some_and(|pp| matches!(buf.text(source, buf.tokens[pp]), "." | "?.")) {
        return false;
    }
    if prev_text.chars().next().is_some_and(is_identifier_start) {
        return matches!(
            prev_text,
            "if" | "unless"
                | "while"
                | "until"
                | "for"
                | "case"
                | "when"
                | "and"
                | "or"
                | "not"
                | "then"
                | "else"
                | "elsif"
                | "do"
                | "begin"
                | "ensure"
                | "in"
                | "return"
                | "throw"
                | "delete"
                | "void"
                | "typeof"
                | "instanceof"
                | "new"
        );
    }
    true
}

fn ruby_method_append_buf(buf: &TokenBuf, source: &str, shift: usize) -> bool {
    let mut cursor = shift;
    let mut continued = false;
    while cursor > 0 {
        cursor -= 1;
        let tok = buf.tokens[cursor];
        if !tok.is_code() {
            continue;
        }
        let text = buf.text(source, tok);
        if text == "\\" && !continued {
            continued = true;
            continue;
        }
        return matches!(text, "." | ":" | "::");
    }
    false
}

#[inline]
fn prev_code_buf(tokens: &[LexToken], before: usize) -> Option<usize> {
    (0..before).rev().find(|&i| tokens[i].is_code())
}

fn finish_ruby_buf(source: &str, buf: &mut TokenBuf) {
    // Pass 1: split_ruby_operators (:: / ?. / != immediately adjacent after a label base)
    let mut split: Vec<LexToken> = Vec::with_capacity(buf.tokens.len());
    let mut prev_label_base = false;
    for idx in 0..buf.tokens.len() {
        let tok = buf.tokens[idx];
        let text = buf.text(source, tok);
        let is_label = tok.is_code() && is_ruby_label_base_str(text);
        let split_pair = if prev_label_base && tok.flag(FLAG_ADJACENT) {
            match text {
                "::" => Some((":", ":")),
                "?." => Some(("?", ".")),
                "!=" => Some(("!", "=")),
                _ => None,
            }
        } else {
            None
        };
        if let Some((a, b)) = split_pair {
            let can_span = !tok.is_synthetic()
                && tok.byte_len() == a.len() + b.len()
                && source
                    .get(tok.start as usize..tok.start as usize + tok.byte_len())
                    .is_some_and(|slice| slice == text);
            let (mut first, mut second) = if can_span {
                let start = tok.start as usize;
                (
                    LexToken::from_source(start, a.len(), TokenKind::Code),
                    LexToken::from_source(start + a.len(), b.len(), TokenKind::Code),
                )
            } else {
                (
                    buf.intern(a, TokenKind::Code),
                    buf.intern(b, TokenKind::Code),
                )
            };
            if tok.flag(FLAG_SPACE_BEFORE) {
                first.set_flag(FLAG_SPACE_BEFORE, true);
            }
            first.set_flag(FLAG_ADJACENT, true);
            second.set_flag(FLAG_ADJACENT, true);
            split.push(first);
            split.push(second);
            prev_label_base = false;
        } else {
            split.push(tok);
            prev_label_base = is_label;
        }
    }

    // Pass 2: normalize_ruby_tokens (@var, suffixes ?/!, label:, :sym, :*, :**)
    buf.tokens.clear();
    let mut index = 0;
    let mut scratch = String::new();
    while index < split.len() {
        let mut tok = split[index];
        let tok_text = buf.text(source, tok);

        if tok.is_code() && tok_text == "@" {
            let mut cursor = index + 1;
            while cursor < split.len()
                && split[cursor].flag(FLAG_ADJACENT)
                && buf.text(source, split[cursor]) == "@"
            {
                cursor += 1;
            }
            if cursor < split.len()
                && split[cursor].flag(FLAG_ADJACENT)
                && split[cursor].is_code()
                && is_ruby_name_start(buf.text(source, split[cursor]))
            {
                scratch.clear();
                for part in &split[index..=cursor] {
                    scratch.push_str(buf.text(source, *part));
                }
                let merged = merged_token(
                    buf,
                    source,
                    tok,
                    split[cursor],
                    &scratch,
                    TokenKind::Code,
                    tok.flags,
                );
                tok = merged;
                index = cursor;
            }
        }

        tok = absorb_ruby_suffixes_buf(&split, &mut index, tok, source, buf, &mut scratch);

        let cur_text = buf.text(source, tok);
        if tok.is_code()
            && is_ruby_label_base_str(cur_text)
            && index + 1 < split.len()
            && split[index + 1].flag(FLAG_ADJACENT)
            && split[index + 1].is_code()
            && buf.text(source, split[index + 1]) == ":"
        {
            scratch.clear();
            scratch.push_str(cur_text);
            scratch.push(':');
            let merged = merged_token(
                buf,
                source,
                tok,
                split[index + 1],
                &scratch,
                TokenKind::Code,
                tok.flags,
            );
            buf.tokens.push(merged);
            index += 2;
            continue;
        }

        if tok.is_code()
            && cur_text == ":"
            && index + 1 < split.len()
            && split[index + 1].flag(FLAG_ADJACENT)
            && split[index + 1].is_code()
        {
            let next_text = buf.text(source, split[index + 1]);
            if next_text.starts_with('@') || is_ruby_name_start(next_text) {
                let mut cursor = index + 1;
                scratch.clear();
                scratch.push(':');
                while cursor < split.len()
                    && split[cursor].flag(FLAG_ADJACENT)
                    && buf.text(source, split[cursor]) == "@"
                {
                    scratch.push('@');
                    cursor += 1;
                }
                if cursor < split.len()
                    && split[cursor].flag(FLAG_ADJACENT)
                    && split[cursor].is_code()
                    && is_ruby_name_start(buf.text(source, split[cursor]))
                {
                    scratch.push_str(buf.text(source, split[cursor]));
                    let mut merged = merged_token(
                        buf,
                        source,
                        tok,
                        split[cursor],
                        &scratch,
                        TokenKind::Code,
                        tok.flags,
                    );
                    index = cursor;
                    merged = absorb_ruby_suffixes_buf(
                        &split,
                        &mut index,
                        merged,
                        source,
                        buf,
                        &mut scratch,
                    );
                    buf.tokens.push(merged);
                    index += 1;
                    continue;
                }
            } else if matches!(next_text, "*" | "**")
                && ruby_operator_colon_allowed_buf(&split, index, source, buf)
            {
                scratch.clear();
                scratch.push(':');
                scratch.push_str(next_text);
                let merged = merged_token(
                    buf,
                    source,
                    tok,
                    split[index + 1],
                    &scratch,
                    TokenKind::Code,
                    tok.flags,
                );
                buf.tokens.push(merged);
                index += 2;
                continue;
            }
        }

        buf.tokens.push(tok);
        index += 1;
    }

    // Pass 3: mark_ruby_member_names in-place
    let mut name_follows = false;
    for idx in 0..buf.tokens.len() {
        let tok = buf.tokens[idx];
        if tok.is_newline() {
            name_follows = false;
            continue;
        }
        let (is_kw, next_follows) = {
            let text = buf.text(source, tok);
            (is_ruby_keyword(text), matches!(text, "." | "def"))
        };
        if name_follows && is_kw {
            buf.tokens[idx].set_flag(FLAG_MEMBER_NAME, true);
        }
        name_follows = next_follows;
    }
}

fn absorb_ruby_suffixes_buf(
    split: &[LexToken],
    index: &mut usize,
    mut tok: LexToken,
    source: &str,
    buf: &mut TokenBuf,
    scratch: &mut String,
) -> LexToken {
    while *index + 1 < split.len()
        && split[*index + 1].flag(FLAG_ADJACENT)
        && split[*index + 1].is_code()
        && ruby_suffix_allowed_str(tok, buf.text(source, tok))
    {
        let suffix = buf.text(source, split[*index + 1]);
        let cur = buf.text(source, tok);
        let allowed = (suffix == "?" && !cur.ends_with('?') && !cur.ends_with('!'))
            || (suffix == "!" && !cur.ends_with('!'));
        if !allowed {
            break;
        }
        scratch.clear();
        scratch.push_str(cur);
        scratch.push_str(suffix);
        let merged = merged_token(
            buf,
            source,
            tok,
            split[*index + 1],
            scratch,
            TokenKind::Code,
            tok.flags,
        );
        tok = merged;
        *index += 1;
    }
    tok
}

fn merged_token(
    buf: &mut TokenBuf,
    source: &str,
    first: LexToken,
    last: LexToken,
    text: &str,
    kind: TokenKind,
    flags: u16,
) -> LexToken {
    if !first.is_synthetic() && !last.is_synthetic() {
        let start = first.start as usize;
        let end = last.start as usize + last.byte_len();
        if end > start && end - start == text.len() && source.get(start..end) == Some(text) {
            let mut out = LexToken::from_source(start, text.len(), kind);
            out.flags = flags;
            return out;
        }
    }
    let mut out = buf.intern(text, kind);
    out.flags = flags;
    out
}

fn ruby_suffix_allowed_str(tok: LexToken, text: &str) -> bool {
    tok.is_code()
        && !text.starts_with('$')
        && text != ":"
        && text != "::"
        && text
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '@' | ':'))
}

fn is_ruby_label_base_str(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn is_ruby_name_start(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
}

fn ruby_operator_colon_allowed_buf(
    split: &[LexToken],
    index: usize,
    source: &str,
    buf: &TokenBuf,
) -> bool {
    if index == 0 || !split[index].flag(FLAG_ADJACENT) {
        return true;
    }
    match buf.text(source, split[index - 1]) {
        "?" | "$" => false,
        "\\" if index > 1
            && split[index - 1].flag(FLAG_ADJACENT)
            && buf.text(source, split[index - 2]) == "?" =>
        {
            false
        }
        _ => true,
    }
}

fn is_ruby_keyword(text: &str) -> bool {
    matches!(
        text,
        "begin"
            | "end"
            | "do"
            | "then"
            | "def"
            | "class"
            | "module"
            | "it"
            | "not"
            | "in"
            | "if"
            | "unless"
            | "else"
            | "elsif"
            | "elseif"
            | "elif"
            | "case"
            | "when"
            | "while"
            | "until"
            | "for"
            | "foreach"
            | "and"
            | "or"
            | "rescue"
            | "ensure"
            | "try"
            | "catch"
            | "finally"
            | "except"
            | "switch"
            | "with"
            | "return"
            | "yield"
    )
}
