use std::collections::HashMap;
use std::fs;
use std::hash::{BuildHasherDefault, Hasher};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::core::model::{FileInfo, FunctionInfo, MetricValue};
use std::sync::Arc;

/// Extensible cache store contract for content-addressed incremental analysis.
pub trait CacheStore: Send + Sync {
    fn lookup_by_stat(&self, path: &str, size: u64, mtime_ns: u128) -> Option<(FileInfo, u64)>;
    fn insert(
        &mut self,
        path: String,
        size: u64,
        mtime_ns: u128,
        content_hash: u64,
        file: FileInfo,
    );
    fn flush(&self);
}

const MAGIC: &[u8; 8] = b"LZRSCCH3";

#[derive(Default)]
struct FnvHasher(u64);

impl Hasher for FnvHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 {
            0xcbf29ce484222325
        } else {
            self.0
        };
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100000001b3);
        }
        self.0 = h;
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FnvHasher>>;

#[derive(Clone, Debug)]
struct CachedRecord {
    size: u64,
    mtime_ns: u128,
    content_hash: u64,
    file: FileInfo,
}

/// Compact single-file binary persistent analysis cache (zero external dependencies).
/// Fast-paths unchanged files via `(byte_len, mtime_ns)` before reading file content,
/// and decodes raw length-prefixed UTF-8 + little-endian integers in linear time.
#[derive(Clone, Debug)]
pub struct AnalysisCache {
    index_path: PathBuf,
    ext_signature: String,
    entries: FastMap<String, CachedRecord>,
}

impl AnalysisCache {
    pub fn open(dir: impl AsRef<Path>, extension_names: &[String]) -> Result<Self, String> {
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create cache dir '{}': {e}", dir.display()))?;
        let mut sorted = extension_names.to_vec();
        sorted.sort();
        let ext_signature = sorted.join(",");
        let (sig_hash, _) = content_hash_128(ext_signature.as_bytes());
        let index_path = dir.join(format!("index-{sig_hash:016x}.lzb"));
        let entries = fs::read(&index_path)
            .ok()
            .and_then(|bytes| deserialize_bin(&bytes, &ext_signature))
            .unwrap_or_default();
        Ok(Self {
            index_path,
            ext_signature,
            entries,
        })
    }

    #[inline]
    pub fn lookup_by_stat(
        &self,
        path: &str,
        size: u64,
        mtime_ns: u128,
    ) -> Option<(&FileInfo, u64)> {
        let rec = self.entries.get(path)?;
        if rec.size == size && rec.mtime_ns == mtime_ns {
            Some((&rec.file, rec.content_hash))
        } else {
            None
        }
    }

    /// Move the cached `FileInfo` out without cloning when no flush is needed.
    #[inline]
    pub fn take_by_stat(
        &mut self,
        path: &str,
        size: u64,
        mtime_ns: u128,
    ) -> Option<(FileInfo, u64)> {
        let matches = self
            .entries
            .get(path)
            .is_some_and(|rec| rec.size == size && rec.mtime_ns == mtime_ns);
        if matches {
            let rec = self.entries.remove(path)?;
            Some((rec.file, rec.content_hash))
        } else {
            None
        }
    }

    pub fn lookup_by_hash(&self, path: &str, content_hash: u64) -> Option<&FileInfo> {
        let rec = self.entries.get(path)?;
        if rec.content_hash == content_hash {
            Some(&rec.file)
        } else {
            None
        }
    }

    pub fn insert(
        &mut self,
        path: String,
        size: u64,
        mtime_ns: u128,
        content_hash: u64,
        file: FileInfo,
    ) {
        self.entries.insert(
            path,
            CachedRecord {
                size,
                mtime_ns,
                content_hash,
                file,
            },
        );
    }

    pub fn flush(&self) {
        let payload = serialize_bin(&self.ext_signature, &self.entries);
        let tmp = self.index_path.with_extension("tmp");
        if fs::write(&tmp, payload).is_ok() {
            let _ = fs::rename(&tmp, &self.index_path);
        }
    }
}

pub fn file_stat(path: &Path) -> Option<(u64, u128)> {
    let meta = fs::metadata(path).ok()?;
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some((meta.len(), mtime_ns))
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

#[inline]
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[inline]
fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[inline]
fn put_i64(out: &mut Vec<u8>, v: i64) {
    out.extend_from_slice(&v.to_le_bytes());
}

#[inline]
fn put_str(out: &mut Vec<u8>, s: &str) {
    put_u32(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

fn serialize_bin(ext_signature: &str, entries: &FastMap<String, CachedRecord>) -> Vec<u8> {
    let mut out = Vec::with_capacity(entries.len() * 256 + 64);
    out.extend_from_slice(MAGIC);
    put_str(&mut out, ext_signature);
    put_u32(&mut out, entries.len() as u32);
    for (path, rec) in entries {
        put_str(&mut out, path);
        put_u64(&mut out, rec.size);
        out.extend_from_slice(&rec.mtime_ns.to_le_bytes());
        put_u64(&mut out, rec.content_hash);
        put_i64(&mut out, rec.file.nloc);
        put_i64(&mut out, rec.file.token_count);
        put_u32(&mut out, rec.file.language_names.len() as u32);
        for lang in &rec.file.language_names {
            put_str(&mut out, lang);
        }
        put_u32(&mut out, rec.file.function_list.len() as u32);
        for f in &rec.file.function_list {
            put_str(&mut out, &f.name);
            put_str(&mut out, &f.long_name);
            put_i64(&mut out, f.start_line);
            put_i64(&mut out, f.end_line);
            put_i64(&mut out, f.nloc);
            put_i64(&mut out, f.cyclomatic_complexity);
            put_i64(&mut out, f.token_count);
            put_i64(&mut out, f.top_nesting_level);
            put_i64(&mut out, f.max_nesting_depth);
            put_i64(&mut out, f.max_nested_structures);
            put_u32(&mut out, f.full_parameters.len() as u32);
            for p in &f.full_parameters {
                put_str(&mut out, p);
            }
            put_u32(&mut out, f.extra.len() as u32);
            for (k, v) in &f.extra {
                put_str(&mut out, k);
                match v {
                    MetricValue::Integer(n) => {
                        out.push(1);
                        put_i64(&mut out, *n);
                    }
                    MetricValue::Float(x) => {
                        out.push(2);
                        put_u64(&mut out, x.to_bits());
                    }
                    MetricValue::Boolean(b) => {
                        out.push(3);
                        out.push(u8::from(*b));
                    }
                    MetricValue::Text(t) => {
                        out.push(4);
                        put_str(&mut out, t);
                    }
                    MetricValue::None => {
                        out.push(0);
                    }
                }
            }
        }
    }
    out
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    #[inline]
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.pos + n > self.bytes.len() {
            return None;
        }
        let slice = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Some(slice)
    }

    #[inline]
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    #[inline]
    fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    #[inline]
    fn u64(&mut self) -> Option<u64> {
        let b = self.take(8)?;
        Some(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    #[inline]
    fn i64(&mut self) -> Option<i64> {
        Some(self.u64()? as i64)
    }

    #[inline]
    fn u128(&mut self) -> Option<u128> {
        let lo = u128::from(self.u64()?);
        let hi = u128::from(self.u64()?);
        Some(lo | (hi << 64))
    }

    #[inline]
    fn string(&mut self) -> Option<String> {
        let len = self.u32()? as usize;
        let slice = self.take(len)?;
        std::str::from_utf8(slice).ok().map(str::to_owned)
    }
}

fn deserialize_bin(bytes: &[u8], expected_ext_sig: &str) -> Option<FastMap<String, CachedRecord>> {
    let mut r = Reader::new(bytes);
    if r.take(8)? != MAGIC {
        return None;
    }
    let ext_sig = r.string()?;
    if ext_sig != expected_ext_sig {
        return None;
    }
    let count = r.u32()? as usize;
    let mut map = FastMap::with_capacity_and_hasher(count, BuildHasherDefault::default());
    for _ in 0..count {
        let path = r.string()?;
        let size = r.u64()?;
        let mtime_ns = r.u128()?;
        let content_hash = r.u64()?;
        let nloc = r.i64()?;
        let token_count = r.i64()?;
        let lang_count = r.u32()? as usize;
        let mut language_names = Vec::with_capacity(lang_count);
        for _ in 0..lang_count {
            language_names.push(r.string()?);
        }
        let shared_path: Arc<str> = Arc::from(path.as_str());
        let fn_count = r.u32()? as usize;
        let mut function_list = Vec::with_capacity(fn_count);
        for _ in 0..fn_count {
            let name = r.string()?;
            let long_name = r.string()?;
            let start_line = r.i64()?;
            let end_line = r.i64()?;
            let fn_nloc = r.i64()?;
            let ccn = r.i64()?;
            let fn_tokens = r.i64()?;
            let top_nesting = r.i64()?;
            let max_nd = r.i64()?;
            let max_ns = r.i64()?;
            let param_count = r.u32()? as usize;
            let mut full_parameters = Vec::with_capacity(param_count);
            for _ in 0..param_count {
                full_parameters.push(r.string()?);
            }
            let extra_count = r.u32()? as usize;
            let mut func = FunctionInfo::new(name, Arc::clone(&shared_path), start_line);
            func.long_name = long_name;
            func.end_line = end_line;
            func.nloc = fn_nloc;
            func.cyclomatic_complexity = ccn;
            func.token_count = fn_tokens;
            func.top_nesting_level = top_nesting;
            func.max_nesting_depth = max_nd;
            func.max_nested_structures = max_ns;
            func.full_parameters = full_parameters;
            for _ in 0..extra_count {
                let k = r.string()?;
                let tag = r.u8()?;
                let v = match tag {
                    0 => MetricValue::None,
                    1 => MetricValue::Integer(r.i64()?),
                    2 => MetricValue::Float(f64::from_bits(r.u64()?)),
                    3 => MetricValue::Boolean(r.u8()? != 0),
                    4 => MetricValue::Text(r.string()?),
                    _ => return None,
                };
                func.extra.insert(k, v);
            }
            function_list.push(func);
        }
        let mut file = FileInfo::new(shared_path, nloc);
        file.token_count = token_count;
        file.language_names = language_names;
        file.function_list = function_list;
        map.insert(
            path,
            CachedRecord {
                size,
                mtime_ns,
                content_hash,
                file,
            },
        );
    }
    Some(map)
}
