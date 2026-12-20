use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use crate::model::FileInformation;

/// Changed line ranges (1-based inclusive `(start, end)`) per repo-relative path.
#[derive(Clone, Debug, Default)]
pub struct GitDiffSelection {
    pub files: BTreeMap<String, Vec<(i64, i64)>>,
}

impl GitDiffSelection {
    pub fn file_paths(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }

    pub fn function_touches_diff(&self, filename: &str, start_line: i64, end_line: i64) -> bool {
        let normalized = filename.trim_start_matches("./");
        let ranges = self
            .files
            .get(normalized)
            .or_else(|| self.files.get(filename));
        let Some(ranges) = ranges else {
            return false;
        };
        if ranges.is_empty() {
            return true;
        }
        ranges
            .iter()
            .any(|&(hstart, hend)| start_line <= hend && end_line >= hstart)
    }

    pub fn filter_functions(&self, files: &mut Vec<FileInformation>) {
        for file in files.iter_mut() {
            let fname = file.filename.clone();
            file.function_list
                .retain(|f| self.function_touches_diff(&fname, f.start_line, f.end_line));
        }
    }
}

/// Runs `git diff --unified=0 --no-color` against `base_ref` (or working tree vs HEAD when None)
/// and parses changed files + added/modified line hunks.
pub fn collect_git_diff(repo_dir: &Path, base_ref: Option<&str>) -> Result<GitDiffSelection, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(repo_dir)
        .arg("diff")
        .arg("--unified=0")
        .arg("--no-color")
        .arg("--diff-filter=ACMRT");
    if let Some(reference) = base_ref {
        if !reference.is_empty() {
            cmd.arg(reference);
        }
    }
    let output = cmd
        .output()
        .map_err(|e| format!("Failed to invoke git diff: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git diff failed: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_unified_diff(&stdout, repo_dir))
}

pub fn parse_unified_diff(diff_text: &str, base_dir: &Path) -> GitDiffSelection {
    let mut selection = GitDiffSelection::default();
    let mut current_file: Option<String> = None;

    for line in diff_text.lines() {
        if let Some(rest) = line.strip_prefix("+++ b/") {
            let path = if base_dir == Path::new(".") {
                rest.to_owned()
            } else {
                base_dir.join(rest).to_string_lossy().into_owned()
            };
            selection.files.entry(path.clone()).or_default();
            current_file = Some(path);
        } else if line.starts_with("+++ /dev/null") {
            current_file = None;
        } else if let Some(hunk) = line.strip_prefix("@@ ") {
            if let Some(file) = &current_file {
                if let Some((start, end)) = parse_hunk_new_range(hunk) {
                    selection.files.entry(file.clone()).or_default().push((start, end));
                }
            }
        }
    }
    selection
}

fn parse_hunk_new_range(hunk: &str) -> Option<(i64, i64)> {
    // Format: `-old_start[,old_count] +new_start[,new_count] @@`
    let plus_pos = hunk.find('+')?;
    let after_plus = &hunk[plus_pos + 1..];
    let end = after_plus
        .find(|c: char| c.is_whitespace() || c == '@')
        .unwrap_or(after_plus.len());
    let spec = &after_plus[..end];
    if let Some((start_s, count_s)) = spec.split_once(',') {
        let start: i64 = start_s.parse().ok()?;
        let count: i64 = count_s.parse().ok()?;
        if count == 0 {
            Some((start, start))
        } else {
            Some((start, start + count - 1))
        }
    } else {
        let start: i64 = spec.parse().ok()?;
        Some((start, start))
    }
}
