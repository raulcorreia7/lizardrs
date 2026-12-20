use crate::analysis::AnalysisContext;
use crate::model::FunctionInfo;
use crate::token::{tokenize_with_options, Token, TokenizeOptions};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThresholdPreset {
    /// Strict 1:1 original Python lizard defaults (CCN=15, NLOC=1000, PARAM=100, ND=7, NS=3, CogC=15).
    Lizard,
    /// Empirically grounded per-language defaults from authoritative style/linter guides
    /// (SonarSource Cognitive Complexity v1.7, NIST/McCabe, MISRA/clang-tidy, Rust Clippy,
    /// Ruff/Pylint, ESLint/SonarJS, Checkstyle/Detekt/SwiftLint, gocyclo/gocognit).
    Recommended,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageThresholds {
    pub ccn: i64,
    pub nloc: i64,
    pub params: i64,
    pub length: Option<i64>,
    pub tokens: Option<i64>,
    pub nd: i64,
    pub ns: i64,
    pub cognitive: i64,
    pub source_note: &'static str,
}

impl Default for LanguageThresholds {
    fn default() -> Self {
        Self::lizard_default()
    }
}

impl LanguageThresholds {
    pub const fn lizard_default() -> Self {
        Self {
            ccn: 15,
            nloc: 1000,
            params: 100,
            length: None,
            tokens: None,
            nd: 7,
            ns: 3,
            cognitive: 15,
            source_note: "lizard 1:1 default",
        }
    }

    pub fn recommended_for(language: &str) -> Self {
        match language {
            "c" | "cpp" | "objectivec" | "objective-c" | "objc" => Self {
                ccn: 15,
                nloc: 80,
                params: 6,
                length: Some(120),
                tokens: None,
                nd: 4,
                ns: 3,
                cognitive: 15,
                source_note: "MISRA C / clang-tidy readability-function-cognitive-complexity / Google C++ Style",
            },
            "rust" => Self {
                ccn: 12,
                nloc: 60,
                params: 7,
                length: Some(100),
                tokens: None,
                nd: 4,
                ns: 3,
                cognitive: 15,
                source_note: "Rust Clippy (too_many_arguments=7, too_many_lines=100, cognitive_complexity=15)",
            },
            "python" | "GDScript" => Self {
                ccn: 10,
                nloc: 50,
                params: 5,
                length: Some(80),
                tokens: None,
                nd: 4,
                ns: 3,
                cognitive: 15,
                source_note: "NIST SP 500-235 McCabe=10 / Ruff C901=10 / Pylint max-args=5 / SonarSource CogC=15",
            },
            "javascript" | "js" | "typescript" | "ts" | "tsx" | "jsx" | "vue" | "svelte" => Self {
                ccn: 10,
                nloc: 50,
                params: 4,
                length: Some(80),
                tokens: None,
                nd: 4,
                ns: 3,
                cognitive: 15,
                source_note: "ESLint complexity=10, max-params=4, max-depth=4 / SonarJS CogC=15",
            },
            "java" | "csharp" | "kotlin" | "swift" | "scala" | "dart" | "groovy" => Self {
                ccn: 10,
                nloc: 50,
                params: 5,
                length: Some(80),
                tokens: None,
                nd: 4,
                ns: 3,
                cognitive: 15,
                source_note: "SonarSource / Checkstyle / Roslyn / Detekt / SwiftLint",
            },
            "go" => Self {
                ccn: 10,
                nloc: 60,
                params: 5,
                length: Some(100),
                tokens: None,
                nd: 4,
                ns: 3,
                cognitive: 15,
                source_note: "gocyclo=10 / gocognit=15 / Effective Go",
            },
            "php" | "ruby" | "perl" | "lua" | "zig" | "solidity" | "r" | "R" => Self {
                ccn: 10,
                nloc: 50,
                params: 5,
                length: Some(80),
                tokens: None,
                nd: 4,
                ns: 3,
                cognitive: 15,
                source_note: "RuboCop / PHPStan / SonarSource CogC=15",
            },
            "ocaml" | "fsharp" | "erlang" => Self {
                ccn: 12,
                nloc: 50,
                params: 5,
                length: Some(80),
                tokens: None,
                nd: 4,
                ns: 3,
                cognitive: 15,
                source_note: "Functional style / SonarSource CogC=15",
            },
            "fortran" | "plsql" | "cobol" | "st" | "ttcn" => Self {
                ccn: 15,
                nloc: 100,
                params: 7,
                length: Some(150),
                tokens: None,
                nd: 5,
                ns: 3,
                cognitive: 15,
                source_note: "Legacy/procedural domain guidelines / SonarSource CogC=15",
            },
            "twig" | "gherkin" => Self {
                ccn: 8,
                nloc: 40,
                params: 4,
                length: Some(60),
                tokens: None,
                nd: 3,
                ns: 3,
                cognitive: 10,
                source_note: "Template/BDD readability guidelines",
            },
            _ => Self {
                ccn: 10,
                nloc: 60,
                params: 5,
                length: Some(100),
                tokens: None,
                nd: 4,
                ns: 3,
                cognitive: 15,
                source_note: "NIST McCabe=10 / SonarSource CogC=15",
            },
        }
    }

    pub fn to_map(&self) -> BTreeMap<String, i64> {
        let mut map = BTreeMap::new();
        map.insert("cyclomatic_complexity".to_owned(), self.ccn);
        map.insert("nloc".to_owned(), self.nloc);
        map.insert("parameter_count".to_owned(), self.params);
        if let Some(len) = self.length {
            map.insert("length".to_owned(), len);
        }
        if let Some(tok) = self.tokens {
            map.insert("token_count".to_owned(), tok);
        }
        map.insert("max_nesting_depth".to_owned(), self.nd);
        map.insert("max_nested_structures".to_owned(), self.ns);
        map.insert("cognitive_complexity".to_owned(), self.cognitive);
        map
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomBlockStyle {
    Brace,
    Indent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomLanguageRule {
    pub name: String,
    pub extensions: Vec<String>,
    pub conditions: Vec<String>,
    pub case_insensitive: bool,
    pub c_comments: bool,
    pub hash_comments: bool,
    pub function_keyword: String,
    pub block_style: CustomBlockStyle,
}

impl CustomLanguageRule {
    pub fn matches_filename(&self, filename: &str) -> bool {
        let Some((_, actual)) = filename.rsplit_once('.') else {
            return false;
        };
        self.extensions
            .iter()
            .any(|ext| actual.eq_ignore_ascii_case(ext.trim_start_matches('.')))
    }

    pub fn analyze_source(&self, filename: &str, code: &str) -> crate::model::FileInformation {
        let options = TokenizeOptions {
            c_comments: self.c_comments,
            hash_comments: self.hash_comments,
            macros: false,
            ..TokenizeOptions::default()
        };
        let tokens = tokenize_with_options(code, options);
        let mut context = AnalysisContext::new(filename, &[], &[]);
        context.language_names = vec![self.name.clone()];
        context.conditions_case_insensitive = self.case_insensitive;
        for cond in &self.conditions {
            context.conditions.insert(cond.clone());
        }
        match self.block_style {
            CustomBlockStyle::Brace => {
                analyze_custom_brace(&self.function_keyword, tokens, &mut context);
            }
            CustomBlockStyle::Indent => {
                analyze_custom_indent(&self.function_keyword, tokens, &mut context);
            }
        }
        context.finish()
    }
}

fn analyze_custom_brace(keyword: &str, tokens: Vec<Token>, context: &mut AnalysisContext) {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        Global,
        Name,
        Params(usize),
        WaitBody,
        Body(usize),
    }
    let mut state = State::Global;
    for token in tokens {
        if token.is_newline() || token.is_comment() {
            let _ = context.process_token_ref(&token);
            continue;
        }
        if token.is_whitespace() {
            continue;
        }
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        let t = processed.text.as_str();
        match state {
            State::Global => {
                if !keyword.is_empty() && t == keyword {
                    context.push_new_function("");
                    state = State::Name;
                }
            }
            State::Name => {
                if t == "(" {
                    context.add_to_function_name("(anonymous)");
                    state = State::Params(1);
                } else if t == "{" {
                    context.add_to_function_name("(anonymous)");
                    state = State::Body(1);
                } else {
                    context.add_to_function_name(t);
                    state = State::WaitBody;
                }
            }
            State::WaitBody => {
                if t == "(" {
                    state = State::Params(1);
                } else if t == "{" {
                    state = State::Body(1);
                } else if t == ";" {
                    context.end_of_function();
                    state = State::Global;
                }
            }
            State::Params(mut depth) => {
                if t == "(" {
                    depth += 1;
                } else if t == ")" {
                    depth -= 1;
                    if depth == 0 {
                        state = State::WaitBody;
                        continue;
                    }
                } else if depth == 1 {
                    context.parameter(t, None);
                }
                state = State::Params(depth);
            }
            State::Body(mut depth) => {
                if t == "{" {
                    depth += 1;
                } else if t == "}" {
                    depth -= 1;
                    if depth == 0 {
                        context.end_of_function();
                        state = State::Global;
                        continue;
                    }
                }
                state = State::Body(depth);
            }
        }
    }
    if matches!(state, State::Body(_)) {
        context.end_of_function();
    }
}

fn analyze_custom_indent(keyword: &str, tokens: Vec<Token>, context: &mut AnalysisContext) {
    let mut current_indent = 0_usize;
    let mut at_line_start = true;
    let mut open_indents: Vec<usize> = Vec::new();
    let mut awaiting_name = false;
    let mut in_params: Option<usize> = None;

    for token in tokens {
        if token.is_newline() {
            let _ = context.process_token_ref(&token);
            at_line_start = true;
            current_indent = 0;
            continue;
        }
        if token.is_whitespace() {
            if at_line_start {
                for ch in token.text.chars() {
                    current_indent += if ch == '\t' { 4 } else { 1 };
                }
            }
            continue;
        }
        if token.is_comment() {
            let _ = context.process_token_ref(&token);
            continue;
        }
        if at_line_start {
            at_line_start = false;
            while let Some(&fn_indent) = open_indents.last() {
                if current_indent <= fn_indent {
                    open_indents.pop();
                    context.end_of_function();
                } else {
                    break;
                }
            }
        }
        let Some(processed) = context.process_token_ref(&token) else {
            continue;
        };
        let t = processed.text.as_str();
        if awaiting_name {
            awaiting_name = false;
            context.add_to_function_name(t);
            continue;
        }
        if let Some(mut depth) = in_params {
            if t == "(" {
                depth += 1;
            } else if t == ")" {
                depth -= 1;
                if depth == 0 {
                    in_params = None;
                    continue;
                }
            } else if depth == 1 {
                context.parameter(t, None);
            }
            in_params = Some(depth);
            continue;
        }
        if !keyword.is_empty() && t == keyword {
            context.push_new_function("");
            open_indents.push(current_indent);
            awaiting_name = true;
        } else if t == "(" && !open_indents.is_empty() && context.current_function.nloc == 1 {
            in_params = Some(1);
        }
    }
    while open_indents.pop().is_some() {
        context.end_of_function();
    }
}

#[derive(Clone, Debug)]
pub struct ProjectConfig {
    pub preset: ThresholdPreset,
    pub defaults: Option<LanguageThresholds>,
    pub languages: BTreeMap<String, LanguageThresholds>,
    pub custom_languages: Vec<CustomLanguageRule>,
    pub exclude_patterns: Vec<String>,
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            preset: ThresholdPreset::Lizard,
            defaults: None,
            languages: BTreeMap::new(),
            custom_languages: Vec::new(),
            exclude_patterns: Vec::new(),
        }
    }
}

impl ProjectConfig {
    pub fn with_preset(preset: ThresholdPreset) -> Self {
        Self {
            preset,
            ..Self::default()
        }
    }

    pub fn load_toml_file(path: &Path) -> Result<Self, String> {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read config '{}': {e}", path.display()))?;
        Self::parse_toml(&content)
    }

    pub fn thresholds_for_languages(&self, language_names: &[String]) -> LanguageThresholds {
        for name in language_names {
            if let Some(cfg) = self.languages.get(name) {
                return cfg.clone();
            }
            let lower = name.to_ascii_lowercase();
            if let Some(cfg) = self.languages.get(&lower) {
                return cfg.clone();
            }
        }
        if let Some(defaults) = &self.defaults {
            return defaults.clone();
        }
        match self.preset {
            ThresholdPreset::Lizard => LanguageThresholds::lizard_default(),
            ThresholdPreset::Recommended => {
                let primary = language_names.first().map(String::as_str).unwrap_or("");
                LanguageThresholds::recommended_for(primary)
            }
        }
    }

    pub fn violated_thresholds(
        &self,
        function: &FunctionInfo,
        language_names: &[String],
        cli_overrides: &BTreeMap<String, i64>,
    ) -> Vec<(String, i64, i64)> {
        let mut effective = self.thresholds_for_languages(language_names).to_map();
        for (metric, limit) in cli_overrides {
            effective.insert(metric.clone(), *limit);
        }
        let mut violations = Vec::new();
        for (metric, limit) in effective {
            if function.forgiven_metrics.contains(&metric) {
                continue;
            }
            if let Some(value) = function.metric(&metric) {
                if let Some(n) = value.as_f64() {
                    if n > limit as f64 {
                        violations.push((metric, n as i64, limit));
                    }
                }
            }
        }
        violations
    }

    pub fn custom_language_for(&self, filename: &str) -> Option<&CustomLanguageRule> {
        self.custom_languages
            .iter()
            .find(|rule| rule.matches_filename(filename))
    }

    /// Zero-dependency TOML subset parser supporting:
    /// - top-level `preset = "lizard" | "recommended"`, `exclude = [...]`
    /// - `[defaults]`
    /// - `[languages.<name>]`
    /// - `[[custom_languages]]`
    pub fn parse_toml(source: &str) -> Result<Self, String> {
        #[derive(Clone, Debug)]
        enum Section {
            Root,
            Defaults,
            Language(String),
            CustomLanguage(usize),
        }

        let mut config = Self::default();
        let mut section = Section::Root;

        for (line_no, raw_line) in source.lines().enumerate() {
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with("[[") && line.ends_with("]]") {
                let name = line[2..line.len() - 2].trim();
                if name == "custom_languages" {
                    config.custom_languages.push(CustomLanguageRule {
                        name: String::new(),
                        extensions: Vec::new(),
                        conditions: vec![
                            "if".to_owned(),
                            "for".to_owned(),
                            "while".to_owned(),
                            "&&".to_owned(),
                            "||".to_owned(),
                        ],
                        case_insensitive: false,
                        c_comments: true,
                        hash_comments: false,
                        function_keyword: "fn".to_owned(),
                        block_style: CustomBlockStyle::Brace,
                    });
                    section = Section::CustomLanguage(config.custom_languages.len() - 1);
                    continue;
                }
                return Err(format!(
                    "Unsupported array table '[[{name}]]' at line {}",
                    line_no + 1
                ));
            }
            if line.starts_with('[') && line.ends_with(']') {
                let name = line[1..line.len() - 1].trim();
                if name == "defaults" {
                    if config.defaults.is_none() {
                        config.defaults = Some(match config.preset {
                            ThresholdPreset::Lizard => LanguageThresholds::lizard_default(),
                            ThresholdPreset::Recommended => LanguageThresholds::recommended_for(""),
                        });
                    }
                    section = Section::Defaults;
                    continue;
                }
                if let Some(lang) = name.strip_prefix("languages.") {
                    let lang = lang.trim().trim_matches('"').to_ascii_lowercase();
                    let base = match config.preset {
                        ThresholdPreset::Lizard => LanguageThresholds::lizard_default(),
                        ThresholdPreset::Recommended => LanguageThresholds::recommended_for(&lang),
                    };
                    config.languages.entry(lang.clone()).or_insert(base);
                    section = Section::Language(lang);
                    continue;
                }
                return Err(format!(
                    "Unsupported section '[{name}]' at line {}",
                    line_no + 1
                ));
            }

            let Some((key, val)) = line.split_once('=') else {
                return Err(format!("Expected key = value at line {}", line_no + 1));
            };
            let key = key.trim();
            let val = val.trim();

            match &section {
                Section::Root => match key {
                    "preset" => {
                        let p = parse_toml_string(val)?;
                        config.preset = match p.as_str() {
                            "lizard" => ThresholdPreset::Lizard,
                            "recommended" => ThresholdPreset::Recommended,
                            _ => {
                                return Err(format!(
                                    "Unknown preset '{p}' at line {} (expected 'lizard' or 'recommended')",
                                    line_no + 1
                                ));
                            }
                        };
                    }
                    "exclude" => {
                        config.exclude_patterns = parse_toml_string_array(val)?;
                    }
                    _ => {
                        return Err(format!(
                            "Unknown top-level key '{key}' at line {}",
                            line_no + 1
                        ));
                    }
                },
                Section::Defaults => {
                    let target = config.defaults.as_mut().expect("defaults initialized");
                    apply_threshold_key(target, key, val, line_no + 1)?;
                }
                Section::Language(lang) => {
                    let target = config.languages.get_mut(lang).expect("language entry");
                    apply_threshold_key(target, key, val, line_no + 1)?;
                }
                Section::CustomLanguage(idx) => {
                    let rule = &mut config.custom_languages[*idx];
                    match key {
                        "name" => rule.name = parse_toml_string(val)?,
                        "extensions" => rule.extensions = parse_toml_string_array(val)?,
                        "conditions" => rule.conditions = parse_toml_string_array(val)?,
                        "case_insensitive" => rule.case_insensitive = parse_toml_bool(val)?,
                        "c_comments" => rule.c_comments = parse_toml_bool(val)?,
                        "hash_comments" => rule.hash_comments = parse_toml_bool(val)?,
                        "function_keyword" => rule.function_keyword = parse_toml_string(val)?,
                        "block_style" => {
                            let style = parse_toml_string(val)?;
                            rule.block_style = match style.as_str() {
                                "brace" => CustomBlockStyle::Brace,
                                "indent" => CustomBlockStyle::Indent,
                                _ => {
                                    return Err(format!(
                                        "Unknown block_style '{style}' at line {}",
                                        line_no + 1
                                    ));
                                }
                            };
                        }
                        _ => {
                            return Err(format!(
                                "Unknown custom_languages key '{key}' at line {}",
                                line_no + 1
                            ));
                        }
                    }
                }
            }
        }
        Ok(config)
    }
}

fn apply_threshold_key(
    target: &mut LanguageThresholds,
    key: &str,
    val: &str,
    line_no: usize,
) -> Result<(), String> {
    let n: i64 = val
        .parse()
        .map_err(|_| format!("Expected integer for '{key}' at line {line_no}"))?;
    match key {
        "ccn" | "cyclomatic_complexity" => target.ccn = n,
        "nloc" => target.nloc = n,
        "params" | "arguments" | "parameter_count" => target.params = n,
        "length" => target.length = Some(n),
        "tokens" | "token_count" => target.tokens = Some(n),
        "nd" | "max_nesting_depth" => target.nd = n,
        "ns" | "max_nested_structures" => target.ns = n,
        "cognitive" | "cognitive_complexity" | "cogc" => target.cognitive = n,
        _ => return Err(format!("Unknown threshold key '{key}' at line {line_no}")),
    }
    Ok(())
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if let Some(q) = in_quote {
            if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == '#' {
            return &line[..idx];
        }
    }
    line
}

fn parse_toml_string(val: &str) -> Result<String, String> {
    let trimmed = val.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        Ok(trimmed[1..trimmed.len() - 1].to_owned())
    } else {
        Err(format!("Expected quoted string, got '{trimmed}'"))
    }
}

fn parse_toml_bool(val: &str) -> Result<bool, String> {
    match val.trim() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!("Expected boolean, got '{other}'")),
    }
}

fn parse_toml_string_array(val: &str) -> Result<Vec<String>, String> {
    let trimmed = val.trim();
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return Err(format!("Expected array [...], got '{trimmed}'"));
    }
    let inner = trimmed[1..trimmed.len() - 1].trim();
    if inner.is_empty() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    let mut start = 0;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for (idx, ch) in inner.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if let Some(q) = in_quote {
            if ch == '\\' && q == '"' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == ',' {
            let part = inner[start..idx].trim();
            if !part.is_empty() {
                items.push(parse_toml_string(part)?);
            }
            start = idx + 1;
        }
    }
    let last = inner[start..].trim();
    if !last.is_empty() {
        items.push(parse_toml_string(last)?);
    }
    Ok(items)
}
