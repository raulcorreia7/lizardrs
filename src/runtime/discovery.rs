use crate::domain::lang::{ReaderSpec, reader_for_filename};
use crate::lex::scan::{has_byte, normalize_newlines_into, word_hash64};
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

fn decode_source_bytes(bytes: Vec<u8>) -> (String, bool) {
    let has_bom = bytes.starts_with(&[0xef, 0xbb, 0xbf]);
    let has_cr = has_byte(&bytes, b'\r');
    match String::from_utf8(bytes) {
        Ok(mut text) => {
            if has_bom {
                text.drain(..3);
            }
            if has_cr {
                let mut norm = String::with_capacity(text.len());
                normalize_newlines_into(&text, &mut norm);
                (norm, true)
            } else {
                (text, true)
            }
        }
        Err(error) => {
            let raw = error.into_bytes();
            let slice = raw.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&raw);
            let lossy = String::from_utf8_lossy(slice);
            if has_cr {
                let mut norm = String::with_capacity(lossy.len());
                normalize_newlines_into(&lossy, &mut norm);
                (norm, false)
            } else {
                (lossy.into_owned(), false)
            }
        }
    }
}

pub fn read_source(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    Ok(decode_source_bytes(bytes).0)
}

pub fn discover_candidate_paths(
    paths: &[String],
    exclude_patterns: &[String],
    languages: &[String],
    use_gitignore: bool,
) -> Vec<CandidateFile> {
    let explicit: BTreeSet<&str> = paths.iter().map(String::as_str).collect();
    let gitignore = if use_gitignore {
        load_gitignore(paths)
    } else {
        None
    };
    let multi_root = paths.len() > 1;
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();

    for path in paths {
        let path_buf = PathBuf::from(path);
        if path_buf.is_file() {
            if !multi_root || seen.insert(path.clone()) {
                result.push(CandidateFile {
                    path: path.clone(),
                    dedup: false,
                });
            }
            continue;
        }

        let mut files = Vec::new();
        let mut dir_stack = Vec::new();
        let mut symlink_ancestors: Option<Vec<(u64, u64)>> = None;
        collect_files(
            &path_buf,
            false,
            &mut dir_stack,
            &mut symlink_ancestors,
            &mut files,
        );
        files.sort();
        result.reserve(files.len());
        for file in files {
            // Fast extension-first check on filename BEFORE allocating String / checking gitignore.
            let filename_os = file.file_name().and_then(|s| s.to_str());
            let maybe_reader = filename_os.and_then(reader_for_filename);
            if let Some(reader) = maybe_reader {
                if !supports(reader, languages) {
                    let name = file.to_string_lossy();
                    if !explicit.contains(name.as_ref()) {
                        continue;
                    }
                }
            } else {
                let name = file.to_string_lossy();
                if !explicit.contains(name.as_ref()) {
                    continue;
                }
            }

            let name = file.to_string_lossy().into_owned();
            if multi_root && explicit.contains(name.as_str()) {
                if seen.insert(name.clone()) {
                    result.push(CandidateFile {
                        path: name,
                        dedup: false,
                    });
                }
                continue;
            }
            if (!exclude_patterns.is_empty()
                && exclude_patterns
                    .iter()
                    .any(|pattern| fnmatch(&name, pattern)))
                || gitignore
                    .as_ref()
                    .is_some_and(|ignore| ignore.matches(&file))
            {
                continue;
            }
            if !multi_root || seen.insert(name.clone()) {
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
    let candidates = discover_candidate_paths(paths, exclude_patterns, languages, use_gitignore);
    let mut content_hashes = BTreeSet::new();
    let mut result = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        if !candidate.dedup {
            result.push(DiscoveredFile {
                path: candidate.path,
                source: None,
            });
            continue;
        }
        match read_and_check_unique(Path::new(&candidate.path), &mut content_hashes) {
            UniqueCheck::Duplicate => {}
            UniqueCheck::Keep(source) => result.push(DiscoveredFile {
                path: candidate.path,
                source,
            }),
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

#[inline]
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

fn collect_files(
    directory: &Path,
    entered_via_symlink: bool,
    dir_stack: &mut Vec<PathBuf>,
    ancestors: &mut Option<Vec<(u64, u64)>>,
    output: &mut Vec<PathBuf>,
) {
    // Only incur `stat()` syscalls for cycle tracking once a directory symlink is actually seen.
    let mut pushed_id = false;
    if entered_via_symlink && ancestors.is_none() {
        let mut ids = Vec::with_capacity(dir_stack.len() + 1);
        for parent in dir_stack.iter() {
            if let Some(id) = directory_id(parent) {
                ids.push(id);
            }
        }
        *ancestors = Some(ids);
    }
    if let Some(ids) = ancestors.as_mut()
        && let Some(id) = directory_id(directory)
    {
        if ids.contains(&id) {
            return;
        }
        ids.push(id);
        pushed_id = true;
    }
    dir_stack.push(directory.to_path_buf());
    let Ok(entries) = fs::read_dir(directory) else {
        dir_stack.pop();
        if pushed_id && let Some(ids) = ancestors.as_mut() {
            ids.pop();
        }
        return;
    };
    let mut directories: Vec<(PathBuf, bool)> = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(ft) = entry.file_type() {
            if ft.is_dir() {
                directories.push((path, false));
            } else if ft.is_file() {
                files.push(path);
            } else if ft.is_symlink() {
                if path.is_dir() {
                    directories.push((path, true));
                } else if path.is_file() {
                    files.push(path);
                }
            }
        } else if path.is_dir() {
            directories.push((path, true));
        } else if path.is_file() {
            files.push(path);
        }
    }
    directories.sort_by(|a, b| a.0.cmp(&b.0));
    files.sort();
    for (subdirectory, is_sym) in directories {
        collect_files(&subdirectory, is_sym, dir_stack, ancestors, output);
    }
    output.extend(files);
    dir_stack.pop();
    if pushed_id && let Some(ids) = ancestors.as_mut() {
        ids.pop();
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
    if hashes.insert(word_hash64(source.as_bytes())) {
        UniqueCheck::Keep(Some(source))
    } else {
        UniqueCheck::Duplicate
    }
}

struct CompiledIgnoreRule {
    negative: bool,
    directory_only: bool,
    has_slash: bool,
    pattern: String,
    slash_star: String,
}

struct Gitignore {
    base: PathBuf,
    rules: Vec<CompiledIgnoreRule>,
}

fn load_gitignore(paths: &[String]) -> Option<Gitignore> {
    for path in paths {
        let base = PathBuf::from(path);
        let Ok(source) = fs::read_to_string(base.join(".gitignore")) else {
            continue;
        };
        let mut rules = Vec::new();
        for raw_line in source.lines() {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let normalized = if trimmed.contains('\\') {
                trimmed.replace('\\', "/")
            } else {
                trimmed.to_owned()
            };
            let (negative, rest) = normalized
                .strip_prefix('!')
                .map_or((false, normalized.as_str()), |p| (true, p));
            let directory_only = rest.ends_with('/');
            let pattern = rest.trim_start_matches('/').trim_end_matches('/');
            if pattern.is_empty() {
                continue;
            }
            let has_slash = pattern.contains('/');
            let slash_star = if has_slash {
                format!("{pattern}/*")
            } else {
                String::new()
            };
            rules.push(CompiledIgnoreRule {
                negative,
                directory_only,
                has_slash,
                pattern: pattern.to_owned(),
                slash_star,
            });
        }
        return Some(Gitignore { base, rules });
    }
    None
}

impl Gitignore {
    fn matches(&self, path: &Path) -> bool {
        if self.rules.is_empty() {
            return false;
        }
        let Ok(relative) = path.strip_prefix(&self.base) else {
            return false;
        };
        let raw_rel = relative.to_string_lossy();
        let rel_owned;
        let rel = if raw_rel.contains('\\') {
            rel_owned = raw_rel.replace('\\', "/");
            rel_owned.as_str()
        } else {
            raw_rel.as_ref()
        };
        let rel_has_slash = rel.contains('/');
        let mut ignored = false;
        for rule in &self.rules {
            if rule.directory_only && !rel_has_slash {
                continue;
            }
            let matched = if rule.has_slash {
                fnmatch(rel, &rule.pattern) || fnmatch(rel, &rule.slash_star)
            } else {
                rel.split('/')
                    .any(|component| fnmatch(component, &rule.pattern))
            };
            if matched {
                ignored = !rule.negative;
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
