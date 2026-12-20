use super::common::{is_code, matching_delimiter, next_code};
use crate::analysis::{AnalysisContext, Nesting};
use crate::reader::ReaderSpec;
use crate::token::{tokenize_c_like, Token};

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["f70", "f90", "f95", "f03", "f08", "f", "for", "ftn", "fpp"],
    language_names: &["fortran"],
    conditions: &["if", "do", "case", ".and.", ".or."],
    tokenize,
    analyze,
};

struct PendingFunction {
    name: String,
    name_index: usize,
    open: Option<usize>,
    close: Option<usize>,
    start_line: i64,
}

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut pending: Option<PendingFunction> = None;
    let mut active_declaration: Option<PendingFunction> = None;

    for index in 0..tokens.len() {
        let token = tokens[index].clone();
        let upper = token.text.to_uppercase();
        if matches!(upper.as_str(), "MODULE" | "PROGRAM") {
            if let Some(name_index) = next_code(&tokens, index + 1) {
                let name = &tokens[name_index].text;
                let procedure = matches!(
                    name.to_uppercase().as_str(),
                    "PROCEDURE" | "FUNCTION" | "SUBROUTINE"
                );
                if is_code(&tokens[name_index]) && (upper == "PROGRAM" || !procedure) {
                    context.add_namespace(name);
                }
            }
        }
        if token.text.eq_ignore_ascii_case("function")
            || token.text.eq_ignore_ascii_case("subroutine")
        {
            pending = fortran_function(&tokens, index, context.current_line);
        }

        let processed = context.process_token(token);
        let actual_line = context.current_line;
        if pending.as_ref().is_some_and(|function| function.name_index == index) {
            let function = pending.take().expect("pending Fortran function");
            context.current_line = function.start_line;
            context.start_function(&function.name);
            context.current_line = actual_line;
            if function.open.is_some() {
                active_declaration = Some(function);
            } else {
                context.add_to_long_name("(");
                context.add_to_long_name(" )");
            }
        }

        if let Some(function) = active_declaration.as_ref() {
            if function.open == Some(index) {
                context.add_to_long_name("(");
                let close = function.close.expect("Fortran parameter close");
                for parameter in tokens[function.open.expect("Fortran parameter open") + 1..close]
                    .iter()
                    .filter(|token| is_code(token))
                {
                    context.parameter(&parameter.text, None);
                }
            } else if function.close == Some(index) {
                context.add_to_long_name(" )");
                active_declaration = None;
            }
        }

        if let Some(processed) = processed {
            let upper = processed.text.to_uppercase();
            if matches!(upper.as_str(), "ENDFUNCTION" | "ENDSUBROUTINE") {
                while matches!(context.nesting_stack.last(), Some(Nesting::Bare)) {
                    context.pop_nesting();
                }
                if matches!(context.nesting_stack.last(), Some(Nesting::Function(_))) {
                    context.pop_nesting();
                }
            } else if upper == "THEN" || upper == "DO" {
                context.add_bare_nesting();
            } else if upper == "ELSE" {
                context.pop_nesting();
                context.add_bare_nesting();
            } else if upper == "ELSEIF" || normalized_space(&upper) == "ELSEIF" {
                context.pop_nesting();
                context.add_condition(1);
            } else if upper == "END" || end_kind(&upper).is_some() {
                context.pop_nesting();
            }
        }
    }
    Ok(())
}

fn fortran_function(
    tokens: &[Token],
    keyword: usize,
    start_line: i64,
) -> Option<PendingFunction> {
    let name_index = next_code(tokens, keyword + 1)?;
    if !is_code(&tokens[name_index]) {
        return None;
    }
    let name = tokens[name_index].text.clone();
    let after_name = next_code(tokens, name_index + 1);
    let (open, close) = if after_name.is_some_and(|index| tokens[index].text == "(") {
        let open = after_name.expect("Fortran parameter open");
        let close = matching_delimiter(tokens, open, "(", ")")?;
        (Some(open), Some(close))
    } else {
        (None, None)
    };
    Some(PendingFunction {
        name,
        name_index,
        open,
        close,
        start_line,
    })
}

fn end_kind(token: &str) -> Option<&'static str> {
    match normalized_space(token).as_str() {
        "ENDFUNCTION" => Some("function"),
        "ENDSUBROUTINE" => Some("subroutine"),
        "ENDIF" => Some("if"),
        "ENDDO" => Some("do"),
        "ENDPROGRAM" => Some("program"),
        "ENDMODULE" => Some("module"),
        "ENDTYPE" => Some("type"),
        "ENDSELECT" => Some("select"),
        _ => None,
    }
}

fn normalized_space(token: &str) -> String {
    token.replace(' ', "").replace('\t', "")
}

fn tokenize(source: &str) -> Vec<Token> {
    let tokens = tokenize_c_like(source);
    let mut result = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].text == "."
            && index + 2 < tokens.len()
            && matches!(tokens[index + 1].text.to_lowercase().as_str(), "and" | "or")
            && tokens[index + 2].text == "."
        {
            result.push(Token::new(format!(".{}.", tokens[index + 1].text.to_lowercase())));
            index += 3;
            continue;
        }
        if tokens[index].text.eq_ignore_ascii_case("end")
            || tokens[index].text.eq_ignore_ascii_case("else")
        {
            let mut next = index + 1;
            while next < tokens.len()
                && tokens[next].is_whitespace()
                && !tokens[next].is_newline()
            {
                next += 1;
            }
            if next < tokens.len()
                && (tokens[index].text.eq_ignore_ascii_case("end")
                    && is_end_keyword(&tokens[next].text)
                    || tokens[index].text.eq_ignore_ascii_case("else")
                        && tokens[next].text.eq_ignore_ascii_case("if"))
            {
                let mut text = tokens[index].text.clone();
                for token in &tokens[index + 1..=next] {
                    text.push_str(&token.text);
                }
                result.push(Token::new(text));
                index = next + 1;
                continue;
            }
        }
        let mut token = tokens[index].clone();
        if token.is_code() {
            let lower = token.text.to_lowercase();
            if matches!(lower.as_str(), "if" | "do" | "case" | ".and." | ".or.") {
                token.text = lower;
            }
        }
        result.push(token);
        index += 1;
    }
    result
}

fn is_end_keyword(token: &str) -> bool {
    [
        "if", "function", "subroutine", "do", "program", "module", "submodule", "type",
        "select", "block", "associate", "where", "forall", "interface",
    ]
    .iter()
    .any(|keyword| token.eq_ignore_ascii_case(keyword))
}
