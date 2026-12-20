use crate::reader::{reader_for_filename, ReaderSpec};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct DiscoveredFile {
    pub path: String,
    pub source: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CandidateFile {
    pub path: String,
    pub dedup: bool,
}

fn normalize_newlines(source: &str) -> String {
    let mut normalized = String::with_capacity(source.len());
    let bytes = source.as_bytes();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\r' {
            normalized.push_str(&source[start..index]);
            normalized.push('\n');
            if index + 1 < bytes.len() && bytes[index + 1] == b'\n' {
                index += 2;
            } else {
                index += 1;
            }
            start = index;
        } else {
            index += 1;
        }
    }
    if start < source.len() {
        normalized.push_str(&source[start..]);
    }
    normalized
}

fn decode_source_bytes(bytes: Vec<u8>) -> (String, bool) {
    let has_bom = bytes.starts_with(&[0xef, 0xbb, 0xbf]);
    let has_cr = bytes.contains(&b'\r');
    match String::from_utf8(bytes) {
        Ok(mut text) => {
            if has_bom {
                text.drain(..3);
            }
            if has_cr {
                (normalize_newlines(&text), true)
            } else {
                (text, true)
            }
        }
        Err(error) => {
            let raw = error.into_bytes();
            let slice = raw.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&raw);
            let lossy = String::from_utf8_lossy(slice);
            let text = if has_cr {
                normalize_newlines(&lossy)
            } else {
                lossy.into_owned()
            };
            (text, false)
        }
    }
}

pub fn read_source(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    Ok(decode_source_bytes(bytes).0)
}

pub fn read_source_and_hash(path: &Path) -> Result<(String, Option<u64>), String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let (source, valid_utf8) = decode_source_bytes(bytes);
    let hash = valid_utf8.then(|| stable_hash(source.as_bytes()));
    Ok((source, hash))
}

pub fn discover_candidate_paths(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
) -> Vec<CandidateFile> {
    let explicit: BTreeSet<String> = paths.iter().cloned().collect();
    let gitignore = if use_gitignore {
        load_gitignore(paths)
    } else {
        None
    };
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();

    for path in paths {
        let path_buf = PathBuf::from(path);
        if path_buf.is_file() {
            if seen.insert(path.clone()) {
                result.push(CandidateFile {
                    path: path.clone(),
                    dedup: false,
                });
            }
            continue;
        }

        let mut files = Vec::new();
        let mut ancestors = Vec::new();
        collect_files(&path_buf, &mut ancestors, &mut files);
        files.sort();
        for file in files {
            let name = file.to_string_lossy().into_owned();
            if explicit.contains(&name) {
                if seen.insert(name.clone()) {
                    result.push(CandidateFile {
                        path: name,
                        dedup: false,
                    });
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
            if seen.insert(name.clone()) {
                result.push(CandidateFile {
                    path: name,
                    dedup: true,
                });
            }
        }
    }
    result
}

pub fn discover_source_files(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
) -> Vec<DiscoveredFile> {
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
                result.push(DiscoveredFile {
                    path: path.clone(),
                    source: None,
                });
            }
            continue;
        }

        let mut files = Vec::new();
        let mut ancestors = Vec::new();
        collect_files(&path_buf, &mut ancestors, &mut files);
        files.sort();
        for file in files {
            let name = file.to_string_lossy().into_owned();
            if explicit.contains(&name) {
                if seen.insert(name.clone()) {
                    result.push(DiscoveredFile {
                        path: name,
                        source: None,
                    });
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
            match read_and_check_unique(&file, &mut content_hashes) {
                UniqueCheck::Duplicate => {}
                UniqueCheck::Keep(source) => {
                    if seen.insert(name.clone()) {
                        result.push(DiscoveredFile { path: name, source });
                    }
                }
            }
        }
    }
    result
}

pub fn get_all_source_files(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
) -> Vec<String> {
    discover_source_files(paths, exclude_patterns, languages, use_gitignore)
        .into_iter()
        .map(|file| file.path)
        .collect()
}

fn supports(reader: &ReaderSpec, languages: &[String]) -> bool {
    reader.supports_language(languages)
}

#[cfg(unix)]
fn directory_id(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).ok().map(|meta| (meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn directory_id(_path: &Path) -> Option<(u64, u64)> {
    None
}

fn collect_files(directory: &Path, ancestors: &mut Vec<(u64, u64)>, output: &mut Vec<PathBuf>) {
    let dir_id = directory_id(directory);
    if let Some(id) = dir_id {
        if ancestors.contains(&id) {
            return;
        }
        ancestors.push(id);
    }
    let Ok(entries) = fs::read_dir(directory) else {
        if dir_id.is_some() {
            ancestors.pop();
        }
        return;
    };
    let mut directories = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(ft) = entry.file_type() {
            if ft.is_dir() {
                directories.push(path);
            } else if ft.is_file() {
                files.push(path);
            } else if ft.is_symlink() {
                if path.is_dir() {
                    directories.push(path);
                } else if path.is_file() {
                    files.push(path);
                }
            }
        } else if path.is_dir() {
            directories.push(path);
        } else if path.is_file() {
            files.push(path);
        }
    }
    directories.sort();
    files.sort();
    for subdirectory in directories {
        collect_files(&subdirectory, ancestors, output);
    }
    output.extend(files);
    if dir_id.is_some() {
        ancestors.pop();
    }
}

enum UniqueCheck {
    Duplicate,
    Keep(Option<String>),
}

fn read_and_check_unique(path: &Path, hashes: &mut BTreeSet<u64>) -> UniqueCheck {
    let Ok(bytes) = fs::read(path) else {
        return UniqueCheck::Keep(None);
    };
    let (source, valid_utf8) = decode_source_bytes(bytes);
    if !valid_utf8 {
        return UniqueCheck::Keep(Some(source));
    }
    if hashes.insert(stable_hash(source.as_bytes())) {
        UniqueCheck::Keep(Some(source))
    } else {
        UniqueCheck::Duplicate
    }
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
            let normalized = if pattern.contains('\\') {
                pattern.replace('\\', "/")
            } else {
                pattern.clone()
            };
            let (negative, pattern) = normalized
                .strip_prefix('!')
                .map_or((false, normalized.as_str()), |pattern| (true, pattern));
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
    let mut ti = 0usize;
    let mut pi = 0usize;
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < text.len() {
        let tc = text[ti..].chars().next().expect("nonempty text slice");
        let pc = pattern[pi..].chars().next();
        match pc {
            Some('*') => {
                pi += 1;
                star_pi = Some(pi);
                star_ti = ti;
            }
            Some('?') => {
                ti += tc.len_utf8();
                pi += 1;
            }
            Some(literal) if literal == tc => {
                ti += tc.len_utf8();
                pi += literal.len_utf8();
            }
            _ => {
                if let Some(sp) = star_pi {
                    let sc = text[star_ti..]
                        .chars()
                        .next()
                        .expect("nonempty star backtrack slice");
                    star_ti += sc.len_utf8();
                    ti = star_ti;
                    pi = sp;
                } else {
                    return false;
                }
            }
        }
    }

    while pattern[pi..].starts_with('*') {
        pi += 1;
    }
    pi == pattern.len()
}
