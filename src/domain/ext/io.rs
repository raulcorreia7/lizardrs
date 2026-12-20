use crate::core::model::FileInfo;
use crate::domain::ext::{Column, Extension, ExtensionArtifact};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Default)]
struct Fan {
    input: i64,
    output: i64,
    general: i64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Identity(usize, usize);

#[derive(Default)]
pub struct FanInOut;

impl Extension for FanInOut {
    fn name(&self) -> &str {
        "io"
    }

    fn needs_tokens(&self) -> bool {
        true
    }

    fn cross_file(&self, files: &mut Vec<FileInfo>) -> Option<ExtensionArtifact> {
        let mut methods = BTreeMap::<String, Identity>::new();
        let mut metrics = BTreeMap::<Identity, Fan>::new();
        for (file_index, file) in files.iter().enumerate() {
            for (function_index, function) in file.function_list.iter().enumerate() {
                metrics.insert(
                    Identity(file_index, function_index),
                    Fan {
                        input: function.fan_in,
                        output: function.fan_out,
                        general: function.general_fan_out,
                    },
                );
            }
        }

        for (file_index, file) in files.iter().enumerate() {
            let mut current_names = BTreeSet::new();
            for (function_index, function) in file.function_list.iter().enumerate() {
                let identity = Identity(file_index, function_index);
                methods.insert(function.unqualified_name().to_owned(), identity);
                current_names.insert(function.unqualified_name().to_owned());
            }

            for identity in methods.values().copied() {
                let tokens = &files[identity.0].function_list[identity.1].tokens;
                let fan = metrics.entry(identity).or_default();
                for name in &current_names {
                    if tokens.iter().any(|token| token.text == *name) {
                        fan.output += 1;
                    }
                }
                let brackets: Vec<usize> = tokens
                    .iter()
                    .enumerate()
                    .filter_map(|(index, token)| (token.text == "(").then_some(index))
                    .collect();
                for index in brackets.into_iter().skip(1) {
                    if let Some(previous) = index.checked_sub(1).and_then(|i| tokens.get(i))
                        && !is_general_boundary(&previous.text)
                    {
                        fan.general += 1;
                    }
                }
            }

            for function in &file.function_list {
                for token in &function.tokens {
                    if let Some(target) = methods.get(&token.text).copied() {
                        metrics.entry(target).or_default().input += 1;
                    }
                }
            }
        }

        for (file_index, file) in files.iter_mut().enumerate() {
            for (function_index, function) in file.function_list.iter_mut().enumerate() {
                let fan = metrics
                    .get(&Identity(file_index, function_index))
                    .copied()
                    .unwrap_or_default();
                function.fan_in = fan.input;
                function.fan_out = fan.output;
                function.general_fan_out = fan.general;
            }
        }
        None
    }

    fn columns(&self) -> Vec<Column> {
        vec![
            Column::new("fan_in")
                .caption(" fan_in ")
                .average_caption(" avg_fan_in "),
            Column::new("fan_out")
                .caption(" fan_out ")
                .average_caption(" avg_fan_out "),
            Column::new("general_fan_out")
                .caption(" general_fan_out ")
                .average_caption(" avg_general_fan_out "),
        ]
    }
}

fn is_general_boundary(text: &str) -> bool {
    matches!(
        text,
        "if" | "else"
            | "elif"
            | "for"
            | "foreach"
            | "while"
            | "do"
            | "try"
            | "catch"
            | "switch"
            | "finally"
            | "except"
            | "with"
            | "("
            | ")"
            | "{"
            | "}"
    )
}
