use crate::core::model::{FileInfo, MetricValue};
use crate::domain::ext::{Extension, ExtensionArtifact};

#[derive(Default)]
pub struct BoolCount;

impl Extension for BoolCount {
    fn name(&self) -> &str {
        "boolcount"
    }

    fn needs_tokens(&self) -> bool {
        true
    }

    fn process_file(&self, file: &mut FileInfo) {
        let count = file
            .tokens
            .iter()
            .filter(|token| token.text.eq_ignore_ascii_case("bool"))
            .count() as i64;
        file.extra
            .insert("bool_count".to_owned(), MetricValue::Integer(count));
    }

    fn cross_file(&self, files: &mut Vec<FileInfo>) -> Option<ExtensionArtifact> {
        let mut bool_total = 0_u64;
        let mut token_total = 0_u64;
        for file in files.iter() {
            if let Some(MetricValue::Integer(count)) = file.extra.get("bool_count") {
                bool_total += *count as u64;
            }
            token_total += file.token_count as u64;
        }
        if token_total == 0 {
            token_total = 1;
        }
        let rate = bool_total as f64 * 100.0 / token_total as f64;
        let content = format!(
            "Total non-comment token: {token_total}\nTotal bool count: {bool_total}\nrate %: {}\n",
            python_float(rate)
        );
        Some(ExtensionArtifact::StdoutText {
            extension: "boolcount".to_owned(),
            content,
        })
    }
}

fn python_float(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.1}")
    } else {
        value.to_string()
    }
}
