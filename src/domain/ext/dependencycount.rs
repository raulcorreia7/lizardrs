use crate::core::model::MetricValue;
use crate::domain::context::AnalysisContext;
use crate::domain::ext::{Column, Extension};
use crate::lex::Token;

pub struct DependencyCount;

impl Extension for DependencyCount {
    fn name(&self) -> &str {
        "dependencycount"
    }

    fn process_token(&self, token: Token, context: &mut AnalysisContext) -> Option<Token> {
        let _ = context
            .current_function
            .extra
            .entry_or_insert("dependency_count", MetricValue::Integer(0));
        let text = token.text.clone();
        let mut expect = context
            .extension_counters
            .get("dependency.expect")
            .copied()
            .unwrap_or(0);
        let mut imports = context
            .extension_lists
            .remove("dependency.imports")
            .unwrap_or_default();
        let mut import_as = context
            .extension_lists
            .remove("dependency.import_as")
            .unwrap_or_default();
        let mut import_as_counter = context
            .extension_counters
            .get("dependency.import_as_counter")
            .copied()
            .unwrap_or(0);

        if text == "import" || text == "#include" {
            expect = if text == "#include" { 1 } else { 2 };
        } else if expect == 1 {
            imports.push(strip_include(&text));
            expect = 0;
        } else if expect == 2 {
            if text == "as" {
                expect = 3;
                import_as_counter = import_as.len() as i64;
                import_as.clear();
            } else if import_as_counter > 4 {
                if let Some(first) = import_as.first() {
                    imports.push(first.clone());
                }
                import_as.clear();
                import_as_counter = 0;
                expect = 0;
            } else if text != "," {
                import_as_counter += 1;
                import_as.push(text.clone());
            }
        } else if expect == 3 && text != "," {
            import_as_counter -= 1;
            imports.push(text.clone());
            if import_as_counter == 0 {
                expect = 0;
            }
        }

        if imports.iter().any(|dependency| dependency == &text)
            && let Some(MetricValue::Integer(value)) =
                context.current_function.extra.get_mut("dependency_count")
        {
            *value += 1;
        }
        context
            .extension_counters
            .insert("dependency.expect".to_owned(), expect);
        context
            .extension_counters
            .insert("dependency.import_as_counter".to_owned(), import_as_counter);
        context
            .extension_lists
            .insert("dependency.imports".to_owned(), imports);
        context
            .extension_lists
            .insert("dependency.import_as".to_owned(), import_as);
        Some(token)
    }

    fn columns(&self) -> Vec<Column> {
        vec![
            Column::new("dependency_count")
                .caption(" dep cnt ")
                .default(MetricValue::Integer(0)),
        ]
    }
}

fn strip_include(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    if characters.len() >= 4 {
        characters[1..characters.len() - 3].iter().collect()
    } else {
        String::new()
    }
}
