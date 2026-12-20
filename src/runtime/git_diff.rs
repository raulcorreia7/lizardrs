use std::collections::BTreeMap;
#[cfg(unix)]
use std::ffi::{CString, c_char, c_int, c_void};
use std::path::Path;
#[cfg(not(unix))]
use std::process::Command;

use crate::core::model::FileInfo;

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

    pub fn filter_functions(&self, files: &mut [FileInfo]) {
        for file in files.iter_mut() {
            let fname = file.filename.clone();
            file.function_list
                .retain(|f| self.function_touches_diff(&fname, f.start_line, f.end_line));
        }
    }
}

/// Runs `git diff --unified=0 --no-color` against `base_ref` (or working tree vs HEAD when None)
/// and parses changed files + added/modified line hunks.
pub fn collect_git_diff(
    repo_dir: &Path,
    base_ref: Option<&str>,
) -> Result<GitDiffSelection, String> {
    let stdout = run_git_diff(repo_dir, base_ref)?;
    Ok(parse_unified_diff(&stdout, repo_dir))
}

#[cfg(unix)]
fn shell_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

#[cfg(unix)]
fn run_git_diff(repo_dir: &Path, base_ref: Option<&str>) -> Result<String, String> {
    // Use POSIX popen directly so BLAZE's JIT never hits std::process::Command's PIDFD_SUPPORTED static.
    unsafe extern "C" {
        fn popen(command: *const c_char, mode: *const c_char) -> *mut c_void;
        fn fread(ptr: *mut c_void, size: usize, nmemb: usize, stream: *mut c_void) -> usize;
        fn pclose(stream: *mut c_void) -> c_int;
    }

    let dir_str = repo_dir.to_string_lossy();
    let mut cmd = format!(
        "git -C {} diff --unified=0 --no-color --diff-filter=ACMRT",
        shell_quote(&dir_str)
    );
    if let Some(reference) = base_ref
        && !reference.is_empty()
    {
        cmd.push(' ');
        cmd.push_str(&shell_quote(reference));
    }
    cmd.push_str(" 2>&1");

    let c_cmd = CString::new(cmd).map_err(|e| format!("Invalid git diff command: {e}"))?;
    let c_mode = CString::new("r").expect("static mode");
    let stream = unsafe { popen(c_cmd.as_ptr(), c_mode.as_ptr()) };
    if stream.is_null() {
        return Err("Failed to invoke git diff via popen".to_owned());
    }

    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = unsafe { fread(buf.as_mut_ptr().cast::<c_void>(), 1, buf.len(), stream) };
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
    }
    let status = unsafe { pclose(stream) };
    let text = String::from_utf8_lossy(&out).into_owned();
    if status != 0 {
        return Err(format!("git diff failed: {}", text.trim()));
    }
    Ok(text)
}

#[cfg(not(unix))]
fn run_git_diff(repo_dir: &Path, base_ref: Option<&str>) -> Result<String, String> {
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
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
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
        } else if let Some(hunk) = line.strip_prefix("@@ ")
            && let Some(file) = &current_file
            && let Some((start, end)) = parse_hunk_new_range(hunk)
        {
            selection
                .files
                .entry(file.clone())
                .or_default()
                .push((start, end));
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
