use crate::core::model::{FileInfo, MetricValue};
use crate::domain::ext::{Column, Extension, ExtensionArtifact};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct DuplicatedParamList;

impl Extension for DuplicatedParamList {
    fn name(&self) -> &str {
        "duplicated_param_list"
    }

    fn separates_text_rows(&self) -> bool {
        true
    }

    fn cross_file(&self, files: &mut Vec<FileInfo>) -> Option<ExtensionArtifact> {
        let mut all = BTreeMap::<String, usize>::new();
        let mut per_file = BTreeMap::<String, usize>::new();
        for file in files.iter() {
            let mut signatures = BTreeSet::new();
            for function in &file.function_list {
                let parameters = function.parameters();
                if parameters.len() >= 5 {
                    let signature = parameters.join(",");
                    *all.entry(signature.clone()).or_default() += 1;
                    signatures.insert(signature);
                }
            }
            for signature in signatures {
                *per_file.entry(signature).or_default() += 1;
            }
        }

        for file in files.iter_mut() {
            for function in &mut file.function_list {
                let signature = function.parameters().join(",");
                let duplicates = all.get(&signature).copied().unwrap_or(0) as i64;
                let in_files = per_file.get(&signature).copied().unwrap_or(0) as i64;
                function.extra.insert(
                    "parameter_list_duplicates".to_owned(),
                    MetricValue::Integer(duplicates),
                );
                function.extra.insert(
                    "parameter_list_duplicated_in_files".to_owned(),
                    MetricValue::Integer(in_files),
                );
            }
        }
        None
    }

    fn cross_file_rows(
        &self,
        files: &mut Vec<FileInfo>,
    ) -> (Option<Vec<FileInfo>>, Option<ExtensionArtifact>) {
        let mut rows = files.clone();
        for file in &mut rows {
            for function in &mut file.function_list {
                function.extra.insert(
                    "parameter_list_duplicates".to_owned(),
                    MetricValue::Integer(0),
                );
                function.extra.insert(
                    "parameter_list_duplicated_in_files".to_owned(),
                    MetricValue::Integer(0),
                );
            }
        }
        let artifact = self.cross_file(files);
        (Some(rows), artifact)
    }

    fn columns(&self) -> Vec<Column> {
        vec![
            Column::new("parameter_list_duplicates")
                .caption(" dup_param_list ")
                .average_caption(" avg_dpl "),
            Column::new("parameter_list_duplicated_in_files")
                .caption(" dup_param_list_f ")
                .average_caption(" avg_dpl_f "),
        ]
    }
}
