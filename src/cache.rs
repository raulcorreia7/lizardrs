use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{FileInformation, FunctionInfo, MetricValue};

const CACHE_VERSION: &str = "lizardrs-cache-v1";

/// Content-addressed persistent file analysis cache (zero external dependencies).
/// Keys entries by `(128-bit content hash, file byte len, extension signature, version)`.
#[derive(Clone, Debug)]
pub struct AnalysisCache {
    dir: PathBuf,
    ext_signature: String,
}

impl AnalysisCache {
    pub fn open(dir: impl AsRef<Path>, extension_names: &[String]) -> Result<Self, String> {
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create cache dir '{}': {e}", dir.display()))?;
        let mut sorted = extension_names.to_vec();
        sorted.sort();
        Ok(Self {
            dir,
            ext_signature: sorted.join(","),
        })
    }

    pub fn key_for(&self, content: &[u8]) -> String {
        let (h1, h2) = content_hash_128(content);
        let (e1, _) = content_hash_128(self.ext_signature.as_bytes());
        format!("{h1:016x}{h2:016x}-{}-{e1:08x}", content.len())
    }

    fn entry_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.lzc"))
    }

    pub fn get(&self, key: &str, filename: &str) -> Option<FileInformation> {
        let data = fs::read_to_string(self.entry_path(key)).ok()?;
        deserialize_file_info(&data, filename)
    }

    pub fn put(&self, key: &str, file: &FileInformation) {
        let payload = serialize_file_info(file);
        let target = self.entry_path(key);
        let tmp = self.dir.join(format!("{key}.tmp"));
        if fs::write(&tmp, payload).is_ok() {
            let _ = fs::rename(&tmp, &target);
        }
    }
}

fn content_hash_128(bytes: &[u8]) -> (u64, u64) {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x243f6a8885a308d3;
    for &b in bytes {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x100000001b3);
        h2 ^= u64::from(b).wrapping_add(0x9e3779b97f4a7c15);
        h2 = h2.wrapping_mul(0xbf58476d1ce4e5b9).rotate_left(27);
    }
    (h1, h2)
}

fn encode_hex(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for &b in s.as_bytes() {
        write!(out, "{b:02x}").expect("hex write");
    }
    out
}

fn decode_hex(s: &str) -> Option<String> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let mut bytes = Vec::with_capacity(s.len() / 2);
    let raw = s.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        let hi = hex_nibble(raw[i])?;
        let lo = hex_nibble(raw[i + 1])?;
        bytes.push((hi << 4) | lo);
        i += 2;
    }
    String::from_utf8(bytes).ok()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn serialize_file_info(file: &FileInformation) -> String {
    let mut out = String::with_capacity(file.function_list.len() * 128 + 128);
    writeln!(
        out,
        "{CACHE_VERSION}\t{}\t{}\t{}",
        file.nloc,
        file.token_count,
        file.language_names.join(",")
    )
    .expect("cache header");
    for f in &file.function_list {
        let mut extras = Vec::new();
        for (k, v) in &f.extra {
            let encoded_val = match v {
                MetricValue::Integer(n) => format!("i{n}"),
                MetricValue::Float(x) => format!("f{x}"),
                MetricValue::Boolean(b) => if *b { "b1".to_owned() } else { "b0".to_owned() },
                MetricValue::Text(t) => format!("t{}", encode_hex(t)),
                MetricValue::None => "n".to_owned(),
            };
            extras.push(format!("{}={encoded_val}", encode_hex(k)));
        }
        let params: Vec<String> = f.full_parameters.iter().map(|p| encode_hex(p)).collect();
        writeln!(
            out,
            "F\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            encode_hex(&f.name),
            encode_hex(&f.long_name),
            f.start_line,
            f.end_line,
            f.nloc,
            f.cyclomatic_complexity,
            f.token_count,
            f.top_nesting_level,
            f.max_nesting_depth,
            f.max_nested_structures,
            params.join(","),
            extras.join(";")
        )
        .expect("cache fn");
    }
    out
}

fn deserialize_file_info(data: &str, filename: &str) -> Option<FileInformation> {
    let mut lines = data.lines();
    let header = lines.next()?;
    let mut hp = header.split('\t');
    if hp.next()? != CACHE_VERSION {
        return None;
    }
    let nloc: i64 = hp.next()?.parse().ok()?;
    let token_count: i64 = hp.next()?.parse().ok()?;
    let langs_str = hp.next().unwrap_or("");
    let mut file = FileInformation::new(filename, nloc);
    file.token_count = token_count;
    file.language_names = if langs_str.is_empty() {
        Vec::new()
    } else {
        langs_str.split(',').map(str::to_owned).collect()
    };

    for line in lines {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 13 || parts[0] != "F" {
            return None;
        }
        let name = decode_hex(parts[1])?;
        let long_name = decode_hex(parts[2])?;
        let start_line: i64 = parts[3].parse().ok()?;
        let end_line: i64 = parts[4].parse().ok()?;
        let fn_nloc: i64 = parts[5].parse().ok()?;
        let ccn: i64 = parts[6].parse().ok()?;
        let fn_tokens: i64 = parts[7].parse().ok()?;
        let top_nesting: i64 = parts[8].parse().ok()?;
        let max_nd: i64 = parts[9].parse().ok()?;
        let max_ns: i64 = parts[10].parse().ok()?;

        let mut func = FunctionInfo::new(name, filename, start_line);
        func.long_name = long_name;
        func.end_line = end_line;
        func.nloc = fn_nloc;
        func.cyclomatic_complexity = ccn;
        func.token_count = fn_tokens;
        func.top_nesting_level = top_nesting;
        func.max_nesting_depth = max_nd;
        func.max_nested_structures = max_ns;
        if !parts[11].is_empty() {
            for phex in parts[11].split(',') {
                func.full_parameters.push(decode_hex(phex)?);
            }
        }
        if !parts[12].is_empty() {
            for kv in parts[12].split(';') {
                let (khex, vraw) = kv.split_once('=')?;
                let key = decode_hex(khex)?;
                let val = if let Some(s) = vraw.strip_prefix('i') {
                    MetricValue::Integer(s.parse().ok()?)
                } else if let Some(s) = vraw.strip_prefix('f') {
                    MetricValue::Float(s.parse().ok()?)
                } else if vraw == "b1" {
                    MetricValue::Boolean(true)
                } else if vraw == "b0" {
                    MetricValue::Boolean(false)
                } else if let Some(s) = vraw.strip_prefix('t') {
                    MetricValue::Text(decode_hex(s)?)
                } else if vraw == "n" {
                    MetricValue::None
                } else {
                    return None;
                };
                func.extra.insert(key, val);
            }
        }
        file.function_list.push(func);
    }
    Some(file)
}
