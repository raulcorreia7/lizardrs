use crate::extension::{Column, Extension};
use crate::model::{FileInformation, SourceToken};
use crate::token::SoftKeyword;

pub struct NestingDepth {
    modified: bool,
    modified_before_nd: bool,
}

impl NestingDepth {
    pub fn new(modified: bool, modified_before_nd: bool) -> Self {
        Self {
            modified,
            modified_before_nd,
        }
    }
}

impl Extension for NestingDepth {
    fn name(&self) -> &str {
        "nd"
    }

    fn needs_tokens(&self) -> bool {
        true
    }

    fn process_file(&self, file: &mut FileInformation) {
        let languages = &file.language_names;
        for function in &mut file.function_list {
            function.max_nesting_depth = nesting_depth(
                &function.tokens,
                languages,
                self.modified,
                self.modified_before_nd,
            );
        }
    }

    fn columns(&self) -> Vec<Column> {
        vec![Column::new("max_nesting_depth")
            .caption("  ND  ")
            .average_caption(" Avg.ND ")]
    }
}

fn nesting_depth(
    tokens: &[SourceToken],
    languages: &[String],
    modified: bool,
    modified_before_nd: bool,
) -> i64 {
    if languages.iter().any(|name| matches!(name.as_str(), "python" | "GDScript")) {
        return indentation_depth(tokens, modified, modified_before_nd);
    }
    let profile = NestingProfile::for_languages(languages);
    let mut depth = 0_i64;
    let mut maximum = 0_i64;
    let mut awaiting = 0_i64;
    let mut blocks = Vec::<NDBlock>::new();
    let mut conditions = 0_i64;
    let mut previous_else = false;
    let mut previous_text: Option<String> = None;
    for token in tokens {
        let text = token.text.as_str();
        match text {
            "(" => conditions += 1,
            ")" => conditions = (conditions - 1).max(0),
            _ => {}
        }
        let grouped_object = text == "{"
            && conditions > 0
            && matches!(previous_text.as_deref(), Some("&&" | "||" | "and" | "or" | "??"));
        let expression_brace = text == "${" || grouped_object;
        if profile.is_block_end(text) {
            match blocks.pop().unwrap_or(NDBlock::Levels(1)) {
                NDBlock::Levels(released) => depth -= released,
                NDBlock::Expression(enclosing) => {
                    depth -= awaiting;
                    awaiting = enclosing;
                }
            }
            if depth < 0 {
                depth = 0;
                awaiting = 0;
                blocks.clear();
            }
            previous_else = false;
        }
        if profile.is_loop(text) && !token.member_name && !token.optional {
            if text != "if" || !previous_else {
                awaiting += 1;
                depth += 1;
                maximum = maximum.max(depth);
            }
            previous_else = false;
        } else if text == "else" && !token.member_name {
            previous_else = true;
        }
        if expression_brace {
            blocks.push(NDBlock::Expression(awaiting));
            awaiting = 0;
        } else if profile.is_block_start(text) {
            blocks.push(NDBlock::Levels(awaiting));
            awaiting = 0;
        } else if text == ";" && conditions == 0 {
            depth -= awaiting;
            awaiting = 0;
            previous_else = false;
        }
        if !text.trim().is_empty() && text != "\n" && text != "\r" {
            previous_text = Some(text.to_owned());
        }
    }
    maximum
}

enum NDBlock {
    Levels(i64),
    Expression(i64),
}

struct NestingProfile {
    loops: &'static [&'static str],
    block_starts: &'static [&'static str],
    block_ends: &'static [&'static str],
}

const DEFAULT_NESTING_PROFILE: NestingProfile = NestingProfile {
    loops: &["if", "for", "foreach", "while", "catch", "case", "try", "def", "do", "?"],
    block_starts: &["{"],
    block_ends: &["}"],
};

const ST_NESTING_PROFILE: NestingProfile = NestingProfile {
    loops: &[
        "if", "case", "for", "while", "repeat", "IF", "CASE", "FOR", "WHILE", "REPEAT",
        "elsif", "ELSIF",
    ],
    block_starts: &["then", "do", "of", "repeat", "THEN", "DO", "OF", "REPEAT"],
    block_ends: &["END", "elsif", "ELSIF"],
};

impl NestingProfile {
    fn for_languages(languages: &[String]) -> Self {
        if languages.iter().any(|name| name == "st") {
            ST_NESTING_PROFILE
        } else if languages.iter().any(|name| name == "twig") {
            Self {
                loops: &["if", "for", "?"],
                ..DEFAULT_NESTING_PROFILE
            }
        } else {
            DEFAULT_NESTING_PROFILE
        }
    }

    fn is_loop(&self, text: &str) -> bool {
        self.loops.contains(&text)
    }

    fn is_block_start(&self, text: &str) -> bool {
        self.block_starts.contains(&text)
    }

    fn is_block_end(&self, text: &str) -> bool {
        self.block_ends.contains(&text)
    }
}

fn is_loop(text: &str) -> bool {
    DEFAULT_NESTING_PROFILE.is_loop(text)
}

fn indentation_depth(
    tokens: &[SourceToken],
    modified: bool,
    modified_before_nd: bool,
) -> i64 {
    let mut maximum = 0_i64;
    let mut depth = 0_i64;
    let mut previous_else = false;
    for token in tokens {
        let text = token.text.as_str();
        if modified && modified_before_nd {
            apply_modified_nd(token, &mut depth, &mut maximum);
        }
        if text == "else" && !token.member_name {
            previous_else = true;
        }
        if is_loop(text) && !token.member_name && !token.optional {
            if text != "if" || !previous_else {
                depth += 1;
                maximum = maximum.max(depth);
            }
            previous_else = false;
        }
        if modified && !modified_before_nd {
            apply_modified_nd(token, &mut depth, &mut maximum);
        }
        if text == ";" {
            previous_else = false;
        }
    }
    maximum
}

fn apply_modified_nd(token: &SourceToken, depth: &mut i64, maximum: &mut i64) {
    match token.soft_keyword {
        SoftKeyword::Match => {
            *depth += 1;
            *maximum = (*maximum).max(*depth);
        }
        SoftKeyword::Case => {
            *depth = (*depth - 1).max(0);
        }
        SoftKeyword::None => {}
    }
}
