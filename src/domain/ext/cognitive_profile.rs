#[derive(Clone, Copy)]
pub(crate) struct CognitiveProfile {
    ifs: &'static [&'static str],
    else_ifs: &'static [&'static str],
    loops: &'static [&'static str],
    do_likes: &'static [&'static str],
    switches: &'static [&'static str],
    catches: &'static [&'static str],
    gotos: &'static [&'static str],
    jumps: &'static [&'static str],
    ternary: bool,
    case_insensitive: bool,
    paren_heads: bool,
    newline_ends_statement: bool,
    nullable_types: bool,
    reserved_structures: bool,
    optional_chaining: bool,
    go: bool,
}

const DEFAULT_PROFILE: CognitiveProfile = CognitiveProfile {
    ifs: &["if"],
    else_ifs: &[],
    loops: &["for", "foreach", "while"],
    do_likes: &["do"],
    switches: &["switch"],
    catches: &["catch"],
    gotos: &["goto"],
    jumps: &["break", "continue"],
    ternary: true,
    case_insensitive: false,
    paren_heads: true,
    newline_ends_statement: false,
    nullable_types: false,
    reserved_structures: false,
    optional_chaining: false,
    go: false,
};

impl CognitiveProfile {
    pub(crate) fn for_languages(languages: &[String]) -> Self {
        let name = languages.first().map(String::as_str).unwrap_or("");
        match name {
            "csharp" => Self {
                loops: &["for", "while", "foreach"],
                nullable_types: true,
                ..DEFAULT_PROFILE
            },
            "java" => Self {
                loops: &["for", "while"],
                ..DEFAULT_PROFILE
            },
            "javascript" | "js" | "typescript" | "ts" | "tsx" | "jsx" | "vue" | "svelte" => Self {
                else_ifs: &["elseif"],
                loops: &["for", "while"],
                gotos: &[],
                newline_ends_statement: true,
                reserved_structures: true,
                optional_chaining: true,
                ..DEFAULT_PROFILE
            },
            "php" => Self {
                else_ifs: &["elseif"],
                switches: &["match", "switch"],
                ..DEFAULT_PROFILE
            },
            "twig" => Self {
                else_ifs: &["elseif"],
                loops: &["for"],
                do_likes: &[],
                switches: &[],
                catches: &[],
                gotos: &[],
                jumps: &[],
                ..DEFAULT_PROFILE
            },
            "kotlin" => Self {
                loops: &["for", "while"],
                switches: &["when"],
                gotos: &[],
                newline_ends_statement: true,
                nullable_types: true,
                ..DEFAULT_PROFILE
            },
            "rust" => Self {
                do_likes: &["loop"],
                switches: &["match"],
                gotos: &[],
                ternary: false,
                paren_heads: false,
                ..DEFAULT_PROFILE
            },
            "lua" => Self {
                else_ifs: &["elseif"],
                loops: &["for", "while"],
                do_likes: &["repeat"],
                switches: &[],
                catches: &[],
                jumps: &[],
                ternary: false,
                ..DEFAULT_PROFILE
            },
            "ruby" => Self {
                ifs: &["if", "unless"],
                else_ifs: &["elseif", "elsif"],
                loops: &["for", "until", "while"],
                do_likes: &[],
                switches: &["case"],
                catches: &["rescue"],
                gotos: &[],
                jumps: &[],
                ternary: false,
                ..DEFAULT_PROFILE
            },
            "perl" => Self {
                ifs: &["if", "unless"],
                else_ifs: &["elsif"],
                loops: &["for", "foreach", "until", "while"],
                switches: &[],
                jumps: &["last", "next", "redo"],
                ..DEFAULT_PROFILE
            },
            "groovy" | "scala" => Self {
                loops: &["for", "while"],
                switches: if name == "scala" {
                    &["match"]
                } else {
                    &["switch"]
                },
                gotos: if name == "scala" { &[] } else { &["goto"] },
                newline_ends_statement: true,
                ..DEFAULT_PROFILE
            },
            "swift" => Self {
                ifs: &["guard", "if"],
                loops: &["for", "while"],
                do_likes: &["repeat"],
                gotos: &[],
                paren_heads: false,
                newline_ends_statement: true,
                nullable_types: true,
                ..DEFAULT_PROFILE
            },
            "go" => Self {
                loops: &["for", "while"],
                do_likes: &[],
                switches: &["select", "switch"],
                ternary: false,
                paren_heads: false,
                newline_ends_statement: true,
                go: true,
                ..DEFAULT_PROFILE
            },
            "fortran" => Self {
                else_ifs: &["elseif"],
                loops: &[],
                switches: &["select"],
                catches: &[],
                jumps: &[],
                ternary: false,
                case_insensitive: true,
                ..DEFAULT_PROFILE
            },
            "plsql" => Self {
                else_ifs: &["elseif"],
                loops: &[],
                switches: &["case"],
                catches: &[],
                jumps: &[],
                ternary: false,
                case_insensitive: true,
                ..DEFAULT_PROFILE
            },
            "erlang" => Self {
                loops: &[],
                do_likes: &[],
                switches: &["case", "receive"],
                gotos: &[],
                jumps: &[],
                ternary: false,
                ..DEFAULT_PROFILE
            },
            "st" => Self {
                else_ifs: &["elsif"],
                do_likes: &["repeat"],
                switches: &["case"],
                catches: &[],
                gotos: &[],
                jumps: &[],
                ternary: false,
                case_insensitive: true,
                ..DEFAULT_PROFILE
            },
            "python" | "GDScript" => Self {
                else_ifs: &["elif"],
                loops: &["for", "while"],
                do_likes: &[],
                switches: &["match"],
                catches: &["except"],
                gotos: &[],
                ..DEFAULT_PROFILE
            },
            "r" | "zig" => Self {
                switches: if name == "zig" { &["switch"] } else { &[] },
                gotos: &[],
                ternary: false,
                ..DEFAULT_PROFILE
            },
            _ => DEFAULT_PROFILE,
        }
    }

    pub(crate) fn is_if(&self, text: &str) -> bool {
        self.contains(self.ifs, text)
    }

    pub(crate) fn is_else_if(&self, text: &str) -> bool {
        self.contains(self.else_ifs, text)
    }

    pub(crate) fn is_loop(&self, text: &str) -> bool {
        self.contains(self.loops, text)
    }

    pub(crate) fn is_do_like(&self, text: &str) -> bool {
        self.contains(self.do_likes, text)
    }

    pub(crate) fn is_switch(&self, text: &str) -> bool {
        self.contains(self.switches, text)
    }

    pub(crate) fn is_catch(&self, text: &str) -> bool {
        self.contains(self.catches, text)
    }

    pub(crate) fn is_goto(&self, text: &str) -> bool {
        self.contains(self.gotos, text)
    }

    pub(crate) fn is_jump(&self, text: &str) -> bool {
        self.contains(self.jumps, text)
    }

    pub(crate) fn is_structure(&self, text: &str) -> bool {
        self.is_if(text)
            || self.is_loop(text)
            || self.is_do_like(text)
            || self.is_switch(text)
            || self.is_catch(text)
    }

    pub(crate) fn ternary(&self) -> bool {
        self.ternary
    }

    pub(crate) fn paren_heads(&self) -> bool {
        self.paren_heads
    }

    pub(crate) fn newline_ends_statement(&self) -> bool {
        self.newline_ends_statement
    }

    pub(crate) fn nullable_types(&self) -> bool {
        self.nullable_types
    }

    pub(crate) fn reserved_structures(&self) -> bool {
        self.reserved_structures
    }

    pub(crate) fn optional_chaining(&self) -> bool {
        self.optional_chaining
    }

    pub(crate) fn is_go(&self) -> bool {
        self.go
    }

    fn contains(&self, role: &[&str], text: &str) -> bool {
        role.iter().any(|candidate| {
            if self.case_insensitive {
                candidate.eq_ignore_ascii_case(text)
            } else {
                *candidate == text
            }
        })
    }
}
