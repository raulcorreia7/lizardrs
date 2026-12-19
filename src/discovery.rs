use crate::reader::{reader_for_filename, ReaderSpec};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn read_source(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    let source = String::from_utf8_lossy(bytes);
    if source.contains('\r') {
        let mut normalized = String::with_capacity(source.len());
        let mut characters = source.chars().peekable();
        while let Some(character) = characters.next() {
            if character == '\r' {
                if characters.peek() == Some(&'\n') {
                    characters.next();
                }
                normalized.push('\n');
            } else {
                normalized.push(character);
            }
        }
        Ok(normalized)
    } else {
        Ok(source.into_owned())
    }
}

pub fn get_all_source_files(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
) -> Vec<String> {
    let explicit: BTreeSet<String> = paths.iter().cloned().collect();
    let gitignore = if use_gitignore {
        load_gitignore(paths)
    } else {
        None
    };
    let mut content_hashes = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();

    for path in paths {
        let path_buf = PathBuf::from(path);
        if path_buf.is_file() {
            if seen.insert(path.clone()) {
                result.push(path.clone());
            }
            continue;
        }

        let mut files = Vec::new();
        collect_files(&path_buf, &mut files);
        files.sort_by(|left, right| left.cmp(right));
        for file in files {
            let name = file.to_string_lossy().into_owned();
            if explicit.contains(&name) {
                if seen.insert(name.clone()) {
                    result.push(name);
                }
                continue;
            }
            let Some(reader) = reader_for_filename(&name) else {
                continue;
            };
            if !supports(reader, languages)
                || exclude_patterns
                    .iter()
                    .any(|pattern| fnmatch(&name, pattern))
                || gitignore.as_ref().is_some_and(|ignore| ignore.matches(&file))
            {
                continue;
            }
            if is_duplicate(&file, &mut content_hashes) && seen.insert(name.clone()) {
                result.push(name);
            }
        }
    }
    result
}

fn supports(reader: &ReaderSpec, languages: &[String]) -> bool {
    reader.supports_language(languages)
}

fn collect_files(directory: &Path, output: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut directories = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            directories.push(path);
        } else if path.is_file() {
            files.push(path);
        }
    }
    directories.sort();
    files.sort();
    for directory in directories {
        collect_files(&directory, output);
    }
    output.extend(files);
}

fn is_duplicate(path: &Path, hashes: &mut BTreeSet<u64>) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return true;
    };
    if std::str::from_utf8(&bytes).is_err() {
        return true;
    }
    let Ok(source) = read_source(path) else {
        return true;
    };
    hashes.insert(stable_hash(source.as_bytes()))
}

fn stable_hash(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn load_gitignore(paths: &[String]) -> Option<Gitignore> {
    for path in paths {
        let base = PathBuf::from(path);
        let Ok(source) = fs::read_to_string(base.join(".gitignore")) else {
            continue;
        };
        let patterns = source
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_owned)
            .collect();
        return Some(Gitignore { base, patterns });
    }
    None
}

struct Gitignore {
    base: PathBuf,
    patterns: Vec<String>,
}

impl Gitignore {
    fn matches(&self, path: &Path) -> bool {
        let Ok(relative) = path.strip_prefix(&self.base) else {
            return false;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        let mut ignored = false;
        for pattern in &self.patterns {
            let (negative, pattern) = pattern
                .strip_prefix('!')
                .map_or((false, pattern.as_str()), |pattern| (true, pattern));
            let directory_only = pattern.ends_with('/');
            let pattern = pattern.trim_start_matches('/').trim_end_matches('/');
            if pattern.is_empty() {
                continue;
            }
            let matched = if pattern.contains('/') {
                fnmatch(&relative, pattern)
                    || fnmatch(&relative, &format!("{pattern}/*"))
            } else {
                relative
                    .split('/')
                    .any(|component| fnmatch(component, pattern))
            };
            if matched && (!directory_only || relative.contains('/')) {
                ignored = !negative;
            }
        }
        ignored
    }
}

pub fn fnmatch(text: &str, pattern: &str) -> bool {
    let text: Vec<char> = text.chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    let mut previous = vec![false; text.len() + 1];
    previous[0] = true;
    for token in pattern {
        let mut current = vec![false; text.len() + 1];
        match token {
            '*' => {
                current[0] = previous[0];
                for index in 1..=text.len() {
                    current[index] = previous[index] || current[index - 1];
                }
            }
            '?' => {
                for index in 1..=text.len() {
                    current[index] = previous[index - 1];
                }
            }
            literal => {
                for index in 1..=text.len() {
                    current[index] = previous[index - 1] && text[index - 1] == literal;
                }
            }
        }
        previous = current;
    }
    previous[text.len()]
}
