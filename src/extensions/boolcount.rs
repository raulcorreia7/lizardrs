use crate::extension::Extension;
use crate::model::{FileInformation, MetricValue};
use std::sync::Mutex;

#[derive(Default)]
pub struct BoolCount {
    totals: Mutex<(u64, u64)>,
}

impl Extension for BoolCount {
    fn name(&self) -> &str {
        "boolcount"
    }

    fn needs_tokens(&self) -> bool {
        true
    }

    fn process_file(&self, file: &mut FileInformation) {
        let count = file
            .tokens
            .iter()
            .filter(|token| token.text.to_lowercase() == "bool")
            .count() as u64;
        file.extra
            .insert("bool_count".to_owned(), MetricValue::Integer(count as i64));
    }

    fn cross_file(&self, files: &mut Vec<FileInformation>) {
        let mut totals = self.totals.lock().expect("bool count lock");
        for file in files.iter() {
            if let Some(MetricValue::Integer(count)) = file.extra.get("bool_count") {
                totals.0 += *count as u64;
            }
            totals.1 += file.token_count as u64;
        }
    }

    fn print_result(&self) {
        let mut totals = self.totals.lock().expect("bool count lock");
        if totals.1 == 0 {
            totals.1 = 1;
        }
        let rate = totals.0 as f64 * 100.0 / totals.1 as f64;
        println!("Total non-comment token: {}", totals.1);
        println!("Total bool count: {}", totals.0);
        println!("rate %: {}", python_float(rate));
    }
}

fn python_float(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.1}")
    } else {
        value.to_string()
    }
}
