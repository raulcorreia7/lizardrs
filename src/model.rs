use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum MetricValue {
    Integer(i64),
    Float(f64),
    Text(String),
    Boolean(bool),
    None,
}

impl MetricValue {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Integer(value) => Some(*value as f64),
            Self::Float(value) => Some(*value),
            Self::Boolean(value) => Some(if *value { 1.0 } else { 0.0 }),
            Self::Text(_) | Self::None => None,
        }
    }
}

impl fmt::Display for MetricValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Integer(value) => write!(formatter, "{value}"),
            Self::Float(value) => write!(formatter, "{value}"),
            Self::Text(value) => formatter.write_str(value),
            Self::Boolean(value) => write!(formatter, "{value}"),
            Self::None => formatter.write_str("None"),
        }
    }
}

impl From<i64> for MetricValue {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<usize> for MetricValue {
    fn from(value: usize) -> Self {
        Self::Integer(value as i64)
    }
}

impl From<f64> for MetricValue {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<String> for MetricValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

#[derive(Clone, Debug)]
pub struct SourceToken {
    pub text: String,
    pub line: i64,
    pub member_name: bool,
    pub soft_keyword: crate::token::SoftKeyword,
    pub optional: bool,
    pub ignored_condition: bool,
    pub indent: usize,
    pub space_before: bool,
    pub formal_end: bool,
    pub jsx_markup: bool,
    pub jsx_child_brace: bool,
    pub jsx_attribute_end: bool,
}

#[derive(Clone, Debug)]
pub struct FunctionInfo {
    pub cyclomatic_complexity: i64,
    pub nloc: i64,
    pub token_count: i64,
    pub name: String,
    pub long_name: String,
    pub start_line: i64,
    pub end_line: i64,
    pub full_parameters: Vec<String>,
    pub parameter_names: Option<Vec<String>>,
    pub filename: String,
    pub top_nesting_level: i64,
    pub nesting_depth: i64,
    pub max_nesting_depth: i64,
    pub max_nested_structures: i64,
    pub fan_in: i64,
    pub fan_out: i64,
    pub general_fan_out: i64,
    pub complex_tags: Option<Vec<(String, i64)>>,
    pub tokens: Vec<SourceToken>,
    pub defined_in_function: bool,
    pub forgiven_metrics: BTreeSet<String>,
    pub extra: BTreeMap<String, MetricValue>,
}

impl FunctionInfo {
    pub fn new(name: impl Into<String>, filename: impl Into<String>, start_line: i64) -> Self {
        let name = name.into();
        Self {
            cyclomatic_complexity: 1,
            nloc: 1,
            token_count: 1,
            long_name: name.clone(),
            name,
            start_line,
            end_line: start_line,
            full_parameters: Vec::new(),
            parameter_names: None,
            filename: filename.into(),
            top_nesting_level: -1,
            nesting_depth: 0,
            max_nesting_depth: 0,
            max_nested_structures: 0,
            fan_in: 0,
            fan_out: 0,
            general_fan_out: 0,
            complex_tags: None,
            tokens: Vec::new(),
            defined_in_function: false,
            forgiven_metrics: BTreeSet::new(),
            extra: BTreeMap::new(),
        }
    }

    pub fn reset_in_place(&mut self, start_line: i64, top_nesting_level: i64) {
        self.cyclomatic_complexity = 1;
        self.nloc = 1;
        self.token_count = 1;
        self.name.clear();
        self.long_name.clear();
        self.start_line = start_line;
        self.end_line = start_line;
        self.full_parameters.clear();
        self.parameter_names = None;
        self.top_nesting_level = top_nesting_level;
        self.nesting_depth = 0;
        self.max_nesting_depth = 0;
        self.max_nested_structures = 0;
        self.fan_in = 0;
        self.fan_out = 0;
        self.general_fan_out = 0;
        self.complex_tags = None;
        self.tokens.clear();
        self.defined_in_function = false;
        self.forgiven_metrics.clear();
        self.extra.clear();
    }

    pub fn unqualified_name(&self) -> &str {
        self.name.rsplit("::").next().unwrap_or(&self.name)
    }

    pub fn location(&self) -> String {
        format!(
            " {}@{}-{}@{}",
            self.name, self.start_line, self.end_line, self.filename
        )
    }

    pub fn length(&self) -> i64 {
        self.end_line - self.start_line + 1
    }

    pub fn parameter_count(&self) -> usize {
        if let Some(names) = &self.parameter_names {
            return names.len();
        }
        self.full_parameters
            .iter()
            .filter(|parameter| {
                parameter_name(parameter).is_some()
                    || matches!(parameter.trim(), "{}" | "[]" | "()")
            })
            .count()
    }

    pub fn parameters(&self) -> Vec<String> {
        if let Some(names) = &self.parameter_names {
            return names.clone();
        }
        self.full_parameters
            .iter()
            .filter_map(|parameter| parameter_name(parameter))
            .collect()
    }

    pub fn add_to_long_name(&mut self, suffix: &str) {
        if let (Some(last), Some(first)) = (self.long_name.chars().last(), suffix.chars().next()) {
            if last.is_alphabetic() && first.is_alphabetic() {
                self.long_name.push(' ');
            }
        }
        self.long_name.push_str(suffix);
    }

    pub fn add_parameter(&mut self, token: &str, name: Option<&str>) {
        if let Some(name) = name {
            self.parameter_names.get_or_insert_with(Vec::new).push(name.to_owned());
            if !self.full_parameters.is_empty() {
                self.add_to_long_name(" ,");
            }
            self.add_to_long_name(&format!(" {token}"));
            self.full_parameters.push(token.to_owned());
            return;
        }

        self.add_to_long_name(&format!(" {token}"));
        if self.full_parameters.is_empty() {
            self.full_parameters.push(token.to_owned());
        } else if token == "," {
            self.full_parameters.push(String::new());
        } else if let Some(last) = self.full_parameters.last_mut() {
            last.push(' ');
            last.push_str(token);
        }
    }

    pub fn add_parameter_declaration(&mut self, declaration: &str, name: Option<&str>) {
        if let Some(name) = name {
            self.parameter_names.get_or_insert_with(Vec::new).push(name.to_owned());
        }
        if !self.full_parameters.is_empty() {
            self.add_to_long_name(" ,");
        }
        self.add_to_long_name(&format!(" {declaration}"));
        let stored = if self.full_parameters.is_empty() {
            declaration.to_owned()
        } else {
            format!(" {declaration}")
        };
        self.full_parameters.push(stored);
    }

    pub fn metric(&self, name: &str) -> Option<MetricValue> {
        match name {
            "nloc" => Some(self.nloc.into()),
            "cyclomatic_complexity" => Some(self.cyclomatic_complexity.into()),
            "token_count" => Some(self.token_count.into()),
            "parameter_count" => Some((self.parameter_count() as i64).into()),
            "length" => Some(self.length().into()),
            "max_nesting_depth" => Some(self.max_nesting_depth.into()),
            "max_nested_structures" => Some(self.max_nested_structures.into()),
            "fan_in" => Some(self.fan_in.into()),
            "fan_out" => Some(self.fan_out.into()),
            "general_fan_out" => Some(self.general_fan_out.into()),
            "location" => Some(self.location().into()),
            _ => self.extra.get(name).cloned(),
        }
    }

    pub fn set_metric(&mut self, name: &str, value: MetricValue) {
        match name {
            "nloc" => self.nloc = numeric(value),
            "cyclomatic_complexity" => self.cyclomatic_complexity = numeric(value),
            "token_count" => self.token_count = numeric(value),
            "max_nesting_depth" => self.max_nesting_depth = numeric(value),
            "max_nested_structures" => self.max_nested_structures = numeric(value),
            "fan_in" => self.fan_in = numeric(value),
            "fan_out" => self.fan_out = numeric(value),
            "general_fan_out" => self.general_fan_out = numeric(value),
            _ => {
                self.extra.insert(name.to_owned(), value);
            }
        }
    }
}

fn numeric(value: MetricValue) -> i64 {
    value.as_f64().unwrap_or(0.0) as i64
}

fn parameter_name(parameter: &str) -> Option<String> {
    let mut cursor = 0;
    while cursor < parameter.len() {
        let character = parameter[cursor..].chars().next().expect("valid cursor");
        if !is_identifier_char(character) {
            cursor += character.len_utf8();
            continue;
        }
        let start = cursor;
        let mut end = cursor;
        while end < parameter.len() {
            let next = parameter[end..].chars().next().expect("valid cursor");
            if !is_identifier_char(next) {
                break;
            }
            end += next.len_utf8();
        }
        if end == parameter.len() {
            return Some(parameter[start..end].to_owned());
        }
        let rest = &parameter[end..];
        let whitespace = rest.chars().next().expect("nonempty suffix");
        if whitespace.is_whitespace() {
            let suffix = &rest[whitespace.len_utf8()..];
            if suffix.starts_with('=') || suffix.starts_with(':') {
                return Some(parameter[start..end].to_owned());
            }
        }
        cursor = end;
    }
    None
}

fn is_identifier_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

#[derive(Clone, Debug)]
pub struct FileInformation {
    pub filename: String,
    pub nloc: i64,
    pub function_list: Vec<FunctionInfo>,
    pub token_count: i64,
    pub extra: BTreeMap<String, MetricValue>,
    pub tokens: Vec<SourceToken>,
    pub language_names: Vec<String>,
}

impl FileInformation {
    pub fn new(filename: impl Into<String>, nloc: i64) -> Self {
        Self {
            filename: filename.into(),
            nloc,
            function_list: Vec::new(),
            token_count: 0,
            extra: BTreeMap::new(),
            tokens: Vec::new(),
            language_names: Vec::new(),
        }
    }

    pub fn ccn(&self) -> i64 {
        self.function_list
            .iter()
            .map(|function| function.cyclomatic_complexity)
            .sum()
    }

    pub fn functions_average(&self, attribute: &str) -> f64 {
        if self.function_list.is_empty() {
            return 0.0;
        }
        let sum: f64 = self
            .function_list
            .iter()
            .filter_map(|function| function.metric(attribute).and_then(|value| value.as_f64()))
            .sum();
        sum / self.function_list.len() as f64
    }

    pub fn average_nloc(&self) -> f64 {
        self.functions_average("nloc")
    }

    pub fn average_token_count(&self) -> f64 {
        self.functions_average("token_count")
    }

    pub fn average_cyclomatic_complexity(&self) -> f64 {
        self.functions_average("cyclomatic_complexity")
    }
}

#[derive(Clone, Debug)]
pub struct AllResult {
    pub result: Vec<FileInformation>,
}

impl AllResult {
    pub fn new(result: Vec<FileInformation>) -> Self {
        Self { result }
    }

    pub fn function_count(&self) -> usize {
        self.result
            .iter()
            .map(|file| file.function_list.len())
            .sum::<usize>()
            .max(1)
    }

    pub fn nloc_in_functions(&self) -> i64 {
        self.result
            .iter()
            .flat_map(|file| &file.function_list)
            .map(|function| function.nloc)
            .sum::<i64>()
            .max(1)
    }

    pub fn as_fileinfo(&self) -> FileInformation {
        FileInformation {
            filename: String::new(),
            nloc: self.result.iter().map(|file| file.nloc).sum(),
            function_list: self
                .result
                .iter()
                .flat_map(|file| file.function_list.clone())
                .collect(),
            token_count: self.result.iter().map(|file| file.token_count).sum(),
            extra: BTreeMap::new(),
            // Aggregate summaries do not duplicate per-file token streams.
            tokens: Vec::new(),
            language_names: Vec::new(),
        }
    }
}
