use super::OutputScheme;
use crate::model::FileInformation;
use std::fmt::Write as _;

pub fn csv(files: &[FileInformation], verbose: bool) -> String {
    csv_with_scheme(files, verbose, &OutputScheme::new())
}

pub fn csv_with_scheme(
    files: &[FileInformation],
    verbose: bool,
    scheme: &OutputScheme,
) -> String {
    let extension_items = scheme.extension_items();
    let mut output = String::new();
    if verbose {
        let mut header = vec![
            "NLOC".to_owned(),
            "CCN".to_owned(),
            "token".to_owned(),
            "PARAM".to_owned(),
            "length".to_owned(),
            "location".to_owned(),
            "file".to_owned(),
            "function".to_owned(),
            "long_name".to_owned(),
            "start".to_owned(),
            "end".to_owned(),
        ];
        header.extend(extension_items.iter().map(|item| {
            item.caption
                .clone()
                .unwrap_or_else(|| "No_caption".to_owned())
        }));
        writeln!(output, "{}", header.join(",")).expect("string write");
    }
    for file in files {
        for function in &file.function_list {
            let location = format!(
                "{}@{}-{}@{}",
                function.name, function.start_line, function.end_line, file.filename
            );
            let mut fields = vec![
                function.nloc.to_string(),
                function.cyclomatic_complexity.to_string(),
                function.token_count.to_string(),
                function.parameter_count().to_string(),
                function.length().to_string(),
                csv_quote(&location),
                csv_quote(&file.filename),
                csv_quote(&function.name),
                csv_quote(&function.long_name),
                function.start_line.to_string(),
                function.end_line.to_string(),
            ];
            fields.extend(extension_items.iter().map(|item| {
                function
                    .metric(&item.value)
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "None".to_owned())
            }));
            writeln!(output, "{}", fields.join(",")).expect("string write");
        }
    }
    output
}

fn csv_quote(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

pub fn xml(files: &[FileInformation], verbose: bool) -> String {
    let function_count = files
        .iter()
        .map(|file| file.function_list.len())
        .sum::<usize>();
    let total_function_nloc = files
        .iter()
        .flat_map(|file| &file.function_list)
        .map(|function| function.nloc)
        .sum::<i64>();
    let total_function_ccn = files
        .iter()
        .flat_map(|file| &file.function_list)
        .map(|function| function.cyclomatic_complexity)
        .sum::<i64>();
    let total_nloc = files.iter().map(|file| file.nloc).sum::<i64>();
    let total_file_ccn = files.iter().map(|file| file.ccn()).sum::<i64>();

    let mut output = String::from(
        "<?xml version=\"1.0\" ?>\n<?xml-stylesheet type=\"text/xsl\" href=\"https://raw.githubusercontent.com/terryyin/lizard/master/lizard.xsl\"?>\n<cppncss>\n",
    );
    output.push_str("  <measure type=\"Function\">\n    <labels>\n      <label>Nr.</label>\n      <label>NCSS</label>\n      <label>CCN</label>\n    </labels>\n");
    let mut number = 0;
    for file in files {
        for function in &file.function_list {
            number += 1;
            let name = if verbose {
                format!(
                    "{} at {}:{}",
                    function.long_name, file.filename, function.start_line
                )
            } else {
                format!(
                    "{}(...) at {}:{}",
                    function.name, file.filename, function.start_line
                )
            };
            writeln!(
                output,
                "    <item name=\"{}\">\n      <value>{number}</value>\n      <value>{}</value>\n      <value>{}</value>\n    </item>",
                xml_escape(&name),
                function.nloc,
                function.cyclomatic_complexity
            )
            .expect("string write");
        }
    }
    if function_count > 0 {
        xml_average(
            &mut output,
            "NCSS",
            total_function_nloc as f64 / function_count as f64,
        );
        xml_average(
            &mut output,
            "CCN",
            total_function_ccn as f64 / function_count as f64,
        );
    }
    output.push_str("  </measure>\n  <measure type=\"File\">\n    <labels>\n      <label>Nr.</label>\n      <label>NCSS</label>\n      <label>CCN</label>\n      <label>Functions</label>\n    </labels>\n");
    for (index, file) in files.iter().enumerate() {
        writeln!(
            output,
            "    <item name=\"{}\">\n      <value>{}</value>\n      <value>{}</value>\n      <value>{}</value>\n      <value>{}</value>\n    </item>",
            xml_escape(&file.filename),
            index + 1,
            file.nloc,
            file.ccn(),
            file.function_list.len()
        )
        .expect("string write");
    }
    if !files.is_empty() {
        xml_average(&mut output, "NCSS", total_nloc as f64 / files.len() as f64);
        xml_average(
            &mut output,
            "CCN",
            total_file_ccn as f64 / files.len() as f64,
        );
        xml_average(
            &mut output,
            "Functions",
            function_count as f64 / files.len() as f64,
        );
    }
    xml_sum(&mut output, "NCSS", total_nloc);
    xml_sum(&mut output, "CCN", total_file_ccn);
    xml_sum(&mut output, "Functions", function_count as i64);
    if function_count > 0 {
        let average_nloc = total_function_nloc as f64 / function_count as f64;
        let average_ccn = total_function_ccn as f64 / function_count as f64;
        xml_average(&mut output, "NCSS", average_nloc);
        xml_average(&mut output, "CCN", average_ccn);
    }
    output.push_str("  </measure>\n</cppncss>\n");
    minidom_indent(output)
}

fn minidom_indent(xml: String) -> String {
    let mut output = String::new();
    for line in xml.lines() {
        let spaces = line.chars().take_while(|character| *character == ' ').count();
        for _ in 0..spaces / 2 {
            output.push('\t');
        }
        output.push_str(&line[spaces..]);
        output.push('\n');
    }
    output.push('\n');
    output
}

fn xml_average(output: &mut String, label: &str, value: f64) {
    writeln!(
        output,
        "    <average label=\"{label}\" value=\"{}\"/>",
        python_float(value)
    )
    .expect("string write");
}

fn xml_sum(output: &mut String, label: &str, value: i64) {
    writeln!(output, "    <sum label=\"{label}\" value=\"{value}\"/>")
        .expect("string write");
}

fn python_float(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.1}")
    } else {
        value.to_string()
    }
}

pub fn checkstyle(files: &[FileInformation]) -> String {
    let mut output = String::from("<?xml version=\"1.0\" ?>\n<checkstyle version=\"4.3\">\n");
    for file in files {
        writeln!(output, "  <file name=\"{}\">", xml_escape(&file.filename))
            .expect("string write");
        for function in &file.function_list {
            let message = format!(
                "{} has {} NLOC, {} CCN, {} token, {} PARAM, {} length",
                function.name,
                function.nloc,
                function.cyclomatic_complexity,
                function.token_count,
                function.parameter_count(),
                function.length()
            );
            writeln!(
                output,
                "    <error line=\"{}\" column=\"0\" severity=\"info\" message=\"{}\" source=\"lizard\"/>",
                function.start_line,
                xml_escape(&message)
            )
            .expect("string write");
        }
        output.push_str("  </file>\n");
    }
    output.push_str("</checkstyle>\n");
    output
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
