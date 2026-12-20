//! Feature-gated panic-safe C ABI (`--features ffi`) exposing an opaque `LizardEngine`
//! handle and UTF-8 buffer return values (JSON, SARIF, CSV, XML, Text, Checkstyle).

use crate::core::config::ProjectConfig;
use crate::runtime::engine::{Engine, EngineBuilder, ScanReport, ScanRequest};
use crate::surface::output::{OutputScheme, ReportFormat, ReportOptions, render_report};
use std::collections::BTreeMap;
use std::ffi::{CStr, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::slice;

/// Opaque engine handle owned by C callers and released with `lizard_engine_free`.
pub struct LizardEngine {
    inner: Engine,
}

/// Owned UTF-8 output buffer returned across the C ABI; release with `lizard_buffer_free`.
#[repr(C)]
pub struct LizardBuffer {
    /// `0` = ok, `1` = threshold warnings exceeded, `2` = invalid argument or runtime error.
    pub status: i32,
    pub warnings: u32,
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl LizardBuffer {
    fn from_string(status: i32, warnings: usize, text: String) -> Self {
        let mut bytes = text.into_bytes();
        let ptr = bytes.as_mut_ptr();
        let len = bytes.len();
        let cap = bytes.capacity();
        std::mem::forget(bytes);
        Self {
            status,
            warnings: warnings as u32,
            ptr,
            len,
            cap,
        }
    }

    fn error(message: impl Into<String>) -> Self {
        Self::from_string(2, 0, message.into())
    }
}

fn format_from_id(format_id: u32) -> Option<ReportFormat> {
    match format_id {
        0 => Some(ReportFormat::Json),
        1 => Some(ReportFormat::Sarif),
        2 => Some(ReportFormat::Csv),
        3 => Some(ReportFormat::Xml),
        4 => Some(ReportFormat::Text),
        5 => Some(ReportFormat::Checkstyle),
        _ => None,
    }
}

/// Creates a new `LizardEngine`. `toml_config_utf8` may be NULL for defaults.
///
/// # Safety
/// If non-null, `toml_config_utf8` must point to a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lizard_engine_new(
    toml_config_utf8: *const c_char,
    threads: u32,
) -> *mut LizardEngine {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut builder = EngineBuilder::new().threads(threads.max(1) as usize);
        if !toml_config_utf8.is_null() {
            // SAFETY: Caller guarantees NUL-terminated UTF-8 string when non-null.
            let cstr = unsafe { CStr::from_ptr(toml_config_utf8) };
            let text = cstr.to_str().ok()?;
            let cfg = ProjectConfig::parse_toml(text).ok()?;
            builder = builder.config(cfg);
        }
        let engine = builder.build().ok()?;
        Some(Box::into_raw(Box::new(LizardEngine { inner: engine })))
    }));
    match result {
        Ok(Some(ptr)) => ptr,
        _ => std::ptr::null_mut(),
    }
}

/// Frees an engine handle previously created by `lizard_engine_new`.
///
/// # Safety
/// `engine` must be null or a pointer returned by `lizard_engine_new` that has not yet been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lizard_engine_free(engine: *mut LizardEngine) {
    if engine.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Pointer was allocated via `Box::into_raw` in `lizard_engine_new`.
        unsafe {
            drop(Box::from_raw(engine));
        }
    }));
}

/// Analyzes an in-memory source buffer and formats the result according to `format_id`
/// (`0=JSON, 1=SARIF, 2=CSV, 3=XML, 4=Text, 5=Checkstyle`).
///
/// # Safety
/// `engine` must be a valid pointer from `lizard_engine_new`; `filename_utf8` must be a valid
/// NUL-terminated UTF-8 string; `src` must point to `src_len` readable bytes (or be null when `src_len == 0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lizard_analyze_buffer(
    engine: *const LizardEngine,
    filename_utf8: *const c_char,
    src: *const u8,
    src_len: usize,
    format_id: u32,
) -> LizardBuffer {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if engine.is_null() || filename_utf8.is_null() || (src_len > 0 && src.is_null()) {
            return LizardBuffer::error("null pointer argument");
        }
        let Some(format) = format_from_id(format_id) else {
            return LizardBuffer::error(format!("invalid format_id {format_id}"));
        };
        // SAFETY: Pointers validated above per contract.
        let engine = unsafe { &*engine };
        let filename = match unsafe { CStr::from_ptr(filename_utf8) }.to_str() {
            Ok(s) => s,
            Err(e) => return LizardBuffer::error(format!("invalid UTF-8 filename: {e}")),
        };
        let bytes = if src_len == 0 {
            &[]
        } else {
            // SAFETY: `src` is non-null and valid for `src_len` bytes.
            unsafe { slice::from_raw_parts(src, src_len) }
        };
        let source = String::from_utf8_lossy(bytes);
        let file = match engine.inner.analyze_source(filename, &source) {
            Ok(f) => f,
            Err(e) => return LizardBuffer::error(e.to_string()),
        };
        let report = ScanReport {
            files: vec![file],
            ..ScanReport::default()
        };
        let scheme = OutputScheme::for_extensions(engine.inner.extensions());
        let rendered = render_report(
            &report,
            format,
            &ReportOptions::default(),
            &scheme,
            engine.inner.config(),
            &BTreeMap::new(),
        );
        let status = i32::from(rendered.warning_count > 0);
        LizardBuffer::from_string(status, rendered.warning_count, rendered.output)
    }));
    result.unwrap_or_else(|_| LizardBuffer::error("panic inside lizard_analyze_buffer"))
}

/// Scans filesystem paths and returns the formatted report.
///
/// # Safety
/// `engine` must be valid; `paths` must point to `path_count` NUL-terminated UTF-8 C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lizard_scan_paths(
    engine: *const LizardEngine,
    paths: *const *const c_char,
    path_count: usize,
    format_id: u32,
) -> LizardBuffer {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if engine.is_null() || (path_count > 0 && paths.is_null()) {
            return LizardBuffer::error("null pointer argument");
        }
        let Some(format) = format_from_id(format_id) else {
            return LizardBuffer::error(format!("invalid format_id {format_id}"));
        };
        // SAFETY: Pointers validated above per contract.
        let engine = unsafe { &*engine };
        let raw_paths = if path_count == 0 {
            &[]
        } else {
            unsafe { slice::from_raw_parts(paths, path_count) }
        };
        let mut path_list = Vec::with_capacity(raw_paths.len());
        for &p in raw_paths {
            if p.is_null() {
                return LizardBuffer::error("null path entry");
            }
            match unsafe { CStr::from_ptr(p) }.to_str() {
                Ok(s) => path_list.push(s.to_owned()),
                Err(e) => return LizardBuffer::error(format!("invalid UTF-8 path: {e}")),
            }
        }
        let report = match engine.inner.scan(&ScanRequest::paths(path_list)) {
            Ok(r) => r,
            Err(e) => return LizardBuffer::error(e.to_string()),
        };
        let scheme = OutputScheme::for_extensions(engine.inner.extensions());
        let rendered = render_report(
            &report,
            format,
            &ReportOptions::default(),
            &scheme,
            engine.inner.config(),
            &BTreeMap::new(),
        );
        let status = i32::from(rendered.warning_count > 0);
        LizardBuffer::from_string(status, rendered.warning_count, rendered.output)
    }));
    result.unwrap_or_else(|_| LizardBuffer::error("panic inside lizard_scan_paths"))
}

/// Releases a `LizardBuffer` returned by `lizard_analyze_buffer` or `lizard_scan_paths`.
///
/// # Safety
/// `buf` must have been returned by `lizard_analyze_buffer` or `lizard_scan_paths` and not freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lizard_buffer_free(buf: LizardBuffer) {
    if buf.ptr.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Matches `Vec::into_bytes` + `forget` in `LizardBuffer::from_string`.
        unsafe {
            drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
        }
    }));
}
