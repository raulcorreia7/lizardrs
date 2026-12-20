use crate::extension::{Column, Extension};
use crate::model::{FileInformation, SourceToken};

pub struct NestedStructures;

impl Extension for NestedStructures {
    fn name(&self) -> &str {
        "ns"
    }

    fn needs_tokens(&self) -> bool {
        true
    }

    fn process_file(&self, file: &mut FileInformation) {
        let languages = &file.language_names;
        for function in &mut file.function_list {
            function.max_nested_structures = nested_structures(&function.tokens, languages);
        }
    }

    fn columns(&self) -> Vec<Column> {
        vec![Column::new("max_nested_structures").caption("  NS  ")]
    }
}

fn nested_structures(tokens: &[SourceToken], languages: &[String]) -> i64 {
    if languages.iter().any(|name| matches!(name.as_str(), "python" | "GDScript")) {
        return indentation_structures(tokens);
    }
    let mut piles = vec![0_i64];
    let mut maximum = 0_i64;
    let mut block_ending = false;
    let mut structure_head = false;
    let mut head_parens = 0_usize;
    let parenthesized_heads = !languages
        .iter()
        .any(|name| matches!(name.as_str(), "kotlin" | "scala"));
    let groovy = languages.iter().any(|name| name == "groovy");
    let reuse_else_if = languages
        .iter()
        .any(|name| matches!(name.as_str(), "svelte" | "vue"));
    for (index, token) in tokens.iter().enumerate() {
        let text = token.text.as_str();
        if structure_head {
            match text {
                "(" => head_parens += 1,
                ")" => {
                    head_parens = head_parens.saturating_sub(1);
                    if head_parens == 0 {
                        structure_head = false;
                        if let Some(current) = piles.last_mut() {
                            *current += 1;
                        }
                        maximum = maximum.max(piles.iter().sum());
                    }
                }
                _ => {}
            }
            continue;
        }
        if block_ending {
            if reuse_else_if
                && text == "else"
                && tokens.get(index + 1).is_some_and(|next| next.text == "if")
            {
                if let Some(current) = piles.last_mut() {
                    *current -= 1;
                }
            } else if groovy {
                if matches!(text, "else" | "elif" | "catch" | "finally") && !token.member_name {
                    if let Some(current) = piles.last_mut() {
                        *current -= 1;
                    }
                } else if let Some(current) = piles.last_mut() {
                    *current = 0;
                }
            }
            block_ending = false;
        }
        match text {
            "{" => piles.push(0),
            "}" => {
                if piles.len() > 1 {
                    piles.pop();
                }
                block_ending = groovy || reuse_else_if;
            }
            ";" => {
                if let Some(current) = piles.last_mut() {
                    *current = 0;
                }
            }
            _ if is_structure(text) && !token.member_name && !token.optional => {
                if parenthesized_heads
                    && tokens.get(index + 1).is_some_and(|next| next.text == "(")
                {
                    structure_head = true;
                    head_parens = 0;
                } else {
                    if let Some(current) = piles.last_mut() {
                        *current += 1;
                    }
                    maximum = maximum.max(piles.iter().sum());
                }
            }
            _ => {}
        }
    }
    maximum
}

fn is_structure(text: &str) -> bool {
    matches!(
        text,
        "if" | "for" | "foreach" | "while" | "do" | "try" | "switch" | "with"
    )
}

fn indentation_structures(tokens: &[SourceToken]) -> i64 {
    let mut maximum = 0_i64;
    let mut depth = 0_i64;
    let mut previous_line: Option<i64> = None;
    for token in tokens {
        if Some(token.line) != previous_line && is_structure(&token.text) && !token.member_name {
            depth += 1;
            maximum = maximum.max(depth);
        }
        previous_line = Some(token.line);
    }
    maximum
}
