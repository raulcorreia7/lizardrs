use crate::core::model::FunctionInfo;

use super::expression::is_python_identifier_or_dollar;

#[derive(Clone, Copy, Debug, Default)]
pub struct BindingEvent {
    pub ended: bool,
    pub in_expression: bool,
    pub initializer_started: bool,
    pub initializer_ended: bool,
    pub root_separator: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BindingSummary {
    pub defaults: i64,
    pub expression_complexity: i64,
    pub confirmed_defaults: i64,
    pub full_parameters: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
struct BindingFrame {
    closing: &'static str,
    initializing: bool,
}

/// Recognize defaults in binding patterns, excluding initializer expressions.
#[derive(Clone, Debug)]
pub struct JavaScriptBindings {
    frames: Vec<BindingFrame>,
    expression_brackets: Vec<&'static str>,
    pub previous: String,
    pub defaults: i64,
    pub parameters: Option<Vec<String>>,
    pub track_function_params: bool,
    pub in_parameter_type: bool,
    generic_depth: usize,
}

pub fn bracket_closer(token: &str) -> Option<&'static str> {
    match token {
        "(" => Some(")"),
        "[" => Some("]"),
        "{" | "${" => Some("}"),
        _ => None,
    }
}

impl JavaScriptBindings {
    pub fn for_function(closing: &'static str) -> Self {
        Self {
            frames: vec![BindingFrame {
                closing,
                initializing: false,
            }],
            expression_brackets: Vec::new(),
            previous: String::new(),
            defaults: 0,
            parameters: None,
            track_function_params: true,
            in_parameter_type: false,
            generic_depth: 0,
        }
    }

    pub fn for_candidate(closing: &'static str, collect_params: bool) -> Self {
        Self {
            frames: vec![BindingFrame {
                closing,
                initializing: false,
            }],
            expression_brackets: Vec::new(),
            previous: String::new(),
            defaults: 0,
            parameters: collect_params.then(Vec::new),
            track_function_params: false,
            in_parameter_type: false,
            generic_depth: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn in_type_literal(&self) -> bool {
        self.in_parameter_type
            && self.frames.first().is_some_and(|f| !f.initializing)
            && (self.frames.iter().skip(1).any(|f| f.closing == "}")
                || self.expression_brackets.contains(&"}"))
    }

    pub fn in_expression(&self) -> bool {
        !self.frames.is_empty()
            && (self.frames.last().is_some_and(|f| f.initializing)
                || !self.expression_brackets.is_empty())
    }

    pub fn at_start(&self) -> bool {
        self.previous.is_empty()
    }

    pub fn at_root(&self) -> bool {
        self.frames.len() == 1 && self.expression_brackets.is_empty()
    }

    pub fn in_object_pattern(&self) -> bool {
        self.frames.last().is_some_and(|f| f.closing == "}")
            && !self.in_parameter_type
            && !self.in_expression()
    }

    pub fn has_parameters_vec(&self) -> bool {
        self.parameters.is_some()
    }

    pub fn read_token(
        &mut self,
        token: &str,
        report: bool,
        mut function: Option<&mut FunctionInfo>,
    ) -> BindingEvent {
        if self.frames.is_empty() {
            return BindingEvent {
                ended: true,
                ..BindingEvent::default()
            };
        }
        let frame_closing = self.frames.last().expect("non-empty").closing;
        let frame_initializing = self.frames.last().expect("non-empty").initializing;
        let initializing = frame_initializing || !self.expression_brackets.is_empty();
        if token == "this" && self.at_start() {
            self.in_parameter_type = true;
        }
        let has_param_sink = self.track_function_params || self.parameters.is_some();
        if has_param_sink
            && matches!(token, "{" | "[")
            && self.at_root()
            && !initializing
            && !self.in_parameter_type
        {
            let placeholder = if token == "{" { "{}" } else { "[]" };
            self.emit_param(placeholder, function.as_deref_mut());
        }
        let initializer_ended = report
            && initializing
            && self.expression_brackets.is_empty()
            && (token == "," || token == frame_closing);
        let root_separator =
            token == "," && self.frames.len() == 1 && self.expression_brackets.is_empty();
        let prev_defaults = self.defaults;

        if !self.expression_brackets.is_empty() {
            if let Some(closer) = bracket_closer(token) {
                self.expression_brackets.push(closer);
            } else if self.expression_brackets.last().copied() == Some(token) {
                self.expression_brackets.pop();
            }
        } else if token == frame_closing {
            self.frames.pop();
        } else if token == "," {
            if let Some(frame) = self.frames.last_mut() {
                frame.initializing = false;
            }
        } else if frame_initializing
            || matches!(token, "(" | "${")
            || (token == "["
                && frame_closing == "}"
                && matches!(self.previous.as_str(), "" | "{" | ","))
        {
            if let Some(closer) = bracket_closer(token) {
                self.expression_brackets.push(closer);
            }
        } else if matches!(token, "[" | "{") {
            self.frames.push(BindingFrame {
                closing: if token == "[" { "]" } else { "}" },
                initializing: false,
            });
        } else if token == "=" {
            self.defaults += 1;
            if let Some(frame) = self.frames.last_mut() {
                frame.initializing = true;
            }
        }

        let ended = self.frames.is_empty();
        if !ended {
            self.previous.clear();
            self.previous.push_str(token);
        }
        if has_param_sink && !ended {
            self.read_parameter(token, initializing, root_separator, function);
        }
        BindingEvent {
            ended,
            in_expression: initializing,
            initializer_started: self.defaults != prev_defaults,
            initializer_ended,
            root_separator,
        }
    }

    fn emit_param(&mut self, token: &str, function: Option<&mut FunctionInfo>) {
        if self.track_function_params {
            if let Some(func) = function {
                func.add_parameter(token, None);
            }
        } else if let Some(params) = &mut self.parameters {
            append_parameter_vec(params, token);
        }
    }

    fn read_parameter(
        &mut self,
        token: &str,
        in_expression: bool,
        root_separator: bool,
        mut function: Option<&mut FunctionInfo>,
    ) {
        if (in_expression && !root_separator) || token == "(" {
            return;
        }
        if token == "," {
            if root_separator && self.generic_depth == 0 {
                self.in_parameter_type = false;
                let non_empty = if self.track_function_params {
                    function
                        .as_ref()
                        .is_some_and(|f| !f.full_parameters.is_empty())
                } else {
                    self.parameters.as_ref().is_some_and(|p| !p.is_empty())
                };
                if non_empty {
                    self.emit_param(",", function);
                }
            }
        } else if token == ":" && self.at_root() {
            self.in_parameter_type = true;
        } else if token == "<" {
            self.generic_depth += 1;
        } else if token == ">" {
            self.generic_depth = self.generic_depth.saturating_sub(1);
        } else if !matches!(token, "*" | "+" | "-" | "/" | "%" | "=" | ".")
            && self.generic_depth == 0
            && !self.in_parameter_type
        {
            let clean = token.replace('?', "");
            if is_python_identifier_or_dollar(&clean) {
                self.emit_param(&clean, function.as_deref_mut());
            }
        }
    }
}

/// Exact equivalent of Python `FunctionInfo._append_parameter(parameters, token)`.
pub fn append_parameter_vec(parameters: &mut Vec<String>, token: &str) {
    if parameters.is_empty() {
        parameters.push(token.to_owned());
    } else if token == "," {
        parameters.push(String::new());
    } else if let Some(last) = parameters.last_mut() {
        last.push(' ');
        last.push_str(token);
    }
}
