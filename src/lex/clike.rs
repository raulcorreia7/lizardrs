pub fn match_wildcard_type_arguments(rest: &str) -> Option<usize> {
    if !rest.starts_with('<') {
        return None;
    }
    let (end, has_own_q) = parse_type_arguments(rest, 0, 3)?;
    has_own_q.then_some(end)
}

pub fn is_grouped_type_argument_token(text: &str) -> bool {
    text.starts_with('<')
        && text.ends_with('>')
        && match_wildcard_type_arguments(text) == Some(text.len())
}

fn skip_type_ws(s: &str, mut pos: usize) -> usize {
    while let Some(ch) = s[pos..].chars().next() {
        if ch.is_whitespace() {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    pos
}

fn is_type_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '.'
}

fn skip_type_annotations(s: &str, mut pos: usize) -> usize {
    loop {
        if !s[pos..].starts_with('@') {
            break;
        }
        let mut end = pos + 1;
        while let Some(ch) = s[end..].chars().next() {
            if is_type_word_char(ch) {
                end += ch.len_utf8();
            } else {
                break;
            }
        }
        if end == pos + 1 {
            break;
        }
        pos = skip_type_ws(s, end);
    }
    pos
}

fn parse_type(s: &str, mut pos: usize, nesting: usize) -> Option<(usize, bool)> {
    pos = skip_type_annotations(s, pos);
    for kw in ["in", "out"] {
        if let Some(after_kw) = s[pos..].strip_prefix(kw)
            && let Some(first_ws) = after_kw.chars().next()
            && first_ws.is_whitespace()
        {
            let next_pos = skip_type_ws(s, pos + kw.len());
            if s[next_pos..].chars().next().is_some_and(is_type_word_char) {
                pos = next_pos;
                break;
            }
        }
    }
    let word_start = pos;
    while let Some(ch) = s[pos..].chars().next() {
        if is_type_word_char(ch) {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    if pos == word_start {
        return None;
    }
    if nesting > 0 {
        let after_ws = skip_type_ws(s, pos);
        if s[after_ws..].starts_with('<')
            && let Some((arg_end, _)) = parse_type_arguments(s, after_ws, nesting)
        {
            pos = arg_end;
        }
    }
    loop {
        let after_ws = skip_type_ws(s, pos);
        if s[after_ws..].starts_with('[') {
            let inside = skip_type_ws(s, after_ws + 1);
            if s[inside..].starts_with(']') {
                pos = inside + 1;
                continue;
            }
        }
        break;
    }
    let nullable = if s[pos..].starts_with('?') {
        pos += 1;
        true
    } else {
        false
    };
    Some((pos, nullable))
}

fn parse_type_arguments(s: &str, mut pos: usize, nesting: usize) -> Option<(usize, bool)> {
    if !s[pos..].starts_with('<') {
        return None;
    }
    pos += 1;
    let mut has_own_q = false;
    loop {
        pos = skip_type_ws(s, pos);
        let ann_end = skip_type_annotations(s, pos);
        if s[ann_end..].starts_with('?') {
            pos = ann_end + 1;
            has_own_q = true;
        } else {
            let (end, nullable) = parse_type(s, pos, nesting.saturating_sub(1))?;
            pos = end;
            if nullable {
                has_own_q = true;
            }
        }
        let before_bound = pos;
        let ws_end = skip_type_ws(s, pos);
        if ws_end > before_bound {
            for kw in ["extends", "super"] {
                if let Some(after_kw) = s[ws_end..].strip_prefix(kw)
                    && let Some(first_ws) = after_kw.chars().next()
                    && first_ws.is_whitespace()
                {
                    let bound_start = skip_type_ws(s, ws_end + kw.len());
                    let (bound_end, bound_nullable) =
                        parse_type(s, bound_start, nesting.saturating_sub(1))?;
                    pos = bound_end;
                    if bound_nullable {
                        has_own_q = true;
                    }
                    break;
                }
            }
        }
        pos = skip_type_ws(s, pos);
        if s[pos..].starts_with(',') {
            pos += 1;
            continue;
        }
        if s[pos..].starts_with('>') {
            return Some((pos + 1, has_own_q));
        }
        return None;
    }
}

pub(crate) fn c_family_digraph_end(source: &str) -> Option<usize> {
    if source.starts_with('<') {
        let colon = c_line_splices_end(source, 1);
        if !source[colon..].starts_with(':') {
            return None;
        }
        let end = colon + 1;
        let second_colon = c_line_splices_end(source, end);
        if source[second_colon..].starts_with(':') {
            let after_second = c_line_splices_end(source, second_colon + 1);
            if !matches!(source[after_second..].chars().next(), Some(':' | '>')) {
                return None;
            }
        }
        return Some(end);
    }
    if source.starts_with(':') {
        let end = c_line_splices_end(source, 1);
        let character = source[end..].chars().next()?;
        if matches!(character, ':' | '>') {
            return Some(end + character.len_utf8());
        }
    }
    None
}

fn c_line_splices_end(source: &str, mut position: usize) -> usize {
    while position < source.len() {
        let start = position;
        let rest = &source[position..];
        if rest.starts_with('\\') {
            position += 1;
        } else if rest.starts_with("??/") {
            position += 3;
        } else {
            break;
        }
        while let Some(character) = source[position..].chars().next() {
            if matches!(character, '\r' | '\n') || !character.is_whitespace() {
                break;
            }
            position += character.len_utf8();
        }
        if source[position..].starts_with("\r\n") {
            position += 2;
        } else if source[position..].starts_with('\n') {
            position += 1;
        } else {
            position = start;
            break;
        }
    }
    position
}

pub(crate) fn cpp_raw_string_end(source: &str) -> Option<usize> {
    for opening in ["u8R\"", "uR\"", "UR\"", "LR\"", "R\""] {
        let Some(rest) = source.strip_prefix(opening) else {
            continue;
        };
        let mut delimiter_end = 0;
        let mut delimiter_chars = 0;
        let content_start = loop {
            let character = rest[delimiter_end..].chars().next()?;
            if character == '(' {
                break delimiter_end + 1;
            }
            if character.is_whitespace()
                || matches!(character, ')' | '\\')
                || delimiter_chars == 16
            {
                return None;
            }
            delimiter_chars += 1;
            delimiter_end += character.len_utf8();
        };
        let delimiter = &rest[..delimiter_end];
        let mut search = content_start;
        while let Some(relative) = rest[search..].find(')') {
            let close = search + relative;
            let after_close = close + 1;
            if rest[after_close..].starts_with(delimiter) {
                let quote = after_close + delimiter.len();
                if rest[quote..].starts_with('"') {
                    return Some(opening.len() + quote + 1);
                }
            }
            search = after_close;
        }
        return None;
    }
    None
}
