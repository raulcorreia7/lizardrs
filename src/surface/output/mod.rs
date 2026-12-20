use crate::core::config::ProjectConfig;
use crate::core::model::FileInfo;
use crate::domain::ext::Extension;
use crate::runtime::engine::ScanReport;
use std::collections::BTreeMap;
use std::sync::Arc;

pub mod html;
pub mod modern;
pub mod scheme;
pub mod structured;
pub mod text;

pub use scheme::{OutputItem, OutputScheme, RenderedReport, ReportOptions};

#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportFormat {
    Text,
    Warnings,
    Msvs,
    Xml,
    Csv,
    Html,
    Checkstyle,
    Json,
    Sarif,
}

/// Extensible report rendering contract.
pub trait Renderer: Send + Sync {
    fn format(&self) -> ReportFormat;
    fn render(
        &self,
        report: &ScanReport,
        options: &ReportOptions,
        scheme: &OutputScheme,
        config: &ProjectConfig,
        cli_thresholds: &BTreeMap<String, i64>,
    ) -> RenderedReport;
}

/// Renders a `ScanReport` into any built-in `ReportFormat`.
pub fn render_report(
    report: &ScanReport,
    format: ReportFormat,
    options: &ReportOptions,
    scheme: &OutputScheme,
    config: &ProjectConfig,
    cli_thresholds: &BTreeMap<String, i64>,
) -> RenderedReport {
    let files = &report.files;
    match format {
        ReportFormat::Text => text::render_with_rows(files, report.rows(), options, scheme),
        ReportFormat::Warnings => text::render_warnings(files, options, scheme, false),
        ReportFormat::Msvs => text::render_warnings(files, options, scheme, true),
        ReportFormat::Xml => RenderedReport::new(structured::xml(files, options.verbose), 0),
        ReportFormat::Csv => RenderedReport::new(
            structured::csv_with_scheme(files, options.verbose, scheme),
            0,
        ),
        ReportFormat::Html => RenderedReport::new(
            html::render(files, options),
            text::count_warnings(files, options),
        ),
        ReportFormat::Checkstyle => RenderedReport::new(structured::checkstyle(files), 0),
        ReportFormat::Json => {
            let warn_count = count_config_warnings(files, config, cli_thresholds);
            RenderedReport::new(
                modern::json_report(files, config, cli_thresholds),
                warn_count,
            )
        }
        ReportFormat::Sarif => {
            let warn_count = count_config_warnings(files, config, cli_thresholds);
            RenderedReport::new(
                modern::sarif_report(files, config, cli_thresholds),
                warn_count,
            )
        }
    }
}

fn count_config_warnings(
    files: &[FileInfo],
    config: &ProjectConfig,
    cli_thresholds: &BTreeMap<String, i64>,
) -> usize {
    let mut count = 0;
    for file in files {
        for func in &file.function_list {
            if !config
                .violated_thresholds(func, &file.language_names, cli_thresholds)
                .is_empty()
            {
                count += 1;
            }
        }
    }
    count
}

impl OutputScheme {
    pub fn for_extensions(extensions: &[Arc<dyn Extension>]) -> Self {
        let mut scheme = Self::new();
        let location = scheme.items.pop().expect("core location column");
        for extension in extensions {
            for column in extension.columns() {
                scheme.items.push(OutputItem {
                    value: column.name,
                    caption: column.caption,
                    average_caption: column.average_caption,
                });
            }
        }
        scheme.items.push(location);
        scheme
    }
}
