#![allow(dead_code)]
//! Compact 16-byte `Copy` `LexToken` and worker-reusable `TokenBuf`.
//!
//! Eliminates per-token heap `String` allocations across all 35 languages while preserving
//! O(1) random-access indexing and arbitrarily nested template interpolations.

use crate::core::token_meta::{SoftKeyword, TokenKind};

const SYNTHETIC_BIT: u32 = 1 << 31;
const LEN_MASK: u32 = !SYNTHETIC_BIT;

pub const FLAG_MEMBER_NAME: u16 = 1 << 0;
pub const FLAG_OPTIONAL: u16 = 1 << 1;
pub const FLAG_IGNORED_CONDITION: u16 = 1 << 2;
pub const FLAG_IN_STRING: u16 = 1 << 3;
pub const FLAG_SPACE_BEFORE: u16 = 1 << 4;
pub const FLAG_INTERP_DELIM: u16 = 1 << 5;
pub const FLAG_ADJACENT: u16 = 1 << 6;

/// Compact 16-byte `Copy` lexical token referencing either `source` or `TokenBuf::pool`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct LexToken {
    pub start: u32,
    pub len_src: u32,
    pub kind: TokenKind,
    pub soft_keyword: SoftKeyword,
    pub flags: u16,
    /// 0 = no interpolation tokens; otherwise 1-based index into `TokenBuf::interp_ranges`.
    pub interp_idx: u32,
}

const _: [(); 16] = [(); std::mem::size_of::<LexToken>()];

impl LexToken {
    #[inline]
    pub const fn from_source(start: usize, len: usize, kind: TokenKind) -> Self {
        Self {
            start: start as u32,
            len_src: (len as u32) & LEN_MASK,
            kind,
            soft_keyword: SoftKeyword::None,
            flags: 0,
            interp_idx: 0,
        }
    }

    #[inline]
    pub const fn from_pool(start: usize, len: usize, kind: TokenKind) -> Self {
        Self {
            start: start as u32,
            len_src: ((len as u32) & LEN_MASK) | SYNTHETIC_BIT,
            kind,
            soft_keyword: SoftKeyword::None,
            flags: 0,
            interp_idx: 0,
        }
    }

    #[inline]
    pub const fn is_synthetic(self) -> bool {
        (self.len_src & SYNTHETIC_BIT) != 0
    }

    #[inline]
    pub const fn byte_len(self) -> usize {
        (self.len_src & LEN_MASK) as usize
    }

    #[inline]
    pub const fn flag(self, bit: u16) -> bool {
        (self.flags & bit) != 0
    }

    #[inline]
    pub fn set_flag(&mut self, bit: u16, value: bool) {
        if value {
            self.flags |= bit;
        } else {
            self.flags &= !bit;
        }
    }

    #[inline]
    pub const fn is_code(self) -> bool {
        self.kind.is_code()
    }

    #[inline]
    pub const fn is_comment(self) -> bool {
        matches!(self.kind, TokenKind::Comment)
    }

    #[inline]
    pub const fn is_whitespace(self) -> bool {
        matches!(self.kind, TokenKind::Whitespace)
    }

    #[inline]
    pub const fn is_newline(self) -> bool {
        matches!(self.kind, TokenKind::Newline)
    }
}

/// Reusable per-worker token arena holding compact `LexToken` slices, synthetic text pool,
/// and nested template interpolation ranges.
#[derive(Default, Debug)]
pub struct TokenBuf {
    pub tokens: Vec<LexToken>,
    pub pool: String,
    pub interp_tokens: Vec<LexToken>,
    pub interp_ranges: Vec<(u32, u32)>,
}

impl TokenBuf {
    pub fn new() -> Self {
        Self {
            tokens: Vec::with_capacity(4096),
            pool: String::new(),
            interp_tokens: Vec::new(),
            interp_ranges: Vec::new(),
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.tokens.clear();
        self.pool.clear();
        self.interp_tokens.clear();
        self.interp_ranges.clear();
    }

    /// Shrinks capacity if an unusually huge file expanded the arena past 256k tokens.
    #[inline]
    pub fn trim_if_oversized(&mut self) {
        if self.tokens.capacity() > 262_144 {
            self.tokens = Vec::with_capacity(8192);
        }
        if self.pool.capacity() > 1024 * 1024 {
            self.pool = String::new();
        }
        if self.interp_tokens.capacity() > 32_768 {
            self.interp_tokens = Vec::new();
            self.interp_ranges = Vec::new();
        }
    }

    #[inline]
    pub fn push_source(&mut self, start: usize, len: usize, kind: TokenKind) -> usize {
        let idx = self.tokens.len();
        self.tokens.push(LexToken::from_source(start, len, kind));
        idx
    }

    #[inline]
    pub fn push_synthetic(&mut self, text: &str, kind: TokenKind) -> usize {
        let start = self.pool.len();
        self.pool.push_str(text);
        let idx = self.tokens.len();
        self.tokens
            .push(LexToken::from_pool(start, text.len(), kind));
        idx
    }

    #[inline]
    pub fn intern(&mut self, text: &str, kind: TokenKind) -> LexToken {
        let start = self.pool.len();
        self.pool.push_str(text);
        LexToken::from_pool(start, text.len(), kind)
    }

    #[inline]
    pub fn attach_interpolation(&mut self, token_idx: usize, nested: &[LexToken]) {
        if nested.is_empty() {
            return;
        }
        let start = self.interp_tokens.len() as u32;
        self.interp_tokens.extend_from_slice(nested);
        let end = self.interp_tokens.len() as u32;
        self.interp_ranges.push((start, end));
        self.tokens[token_idx].interp_idx = self.interp_ranges.len() as u32;
    }

    #[inline]
    pub fn text<'a>(&'a self, source: &'a str, token: LexToken) -> &'a str {
        let start = token.start as usize;
        let len = token.byte_len();
        if token.is_synthetic() {
            &self.pool[start..start + len]
        } else {
            &source[start..start + len]
        }
    }

    #[inline]
    pub fn interpolation(&self, token: LexToken) -> &[LexToken] {
        if token.interp_idx == 0 {
            return &[];
        }
        let (start, end) = self.interp_ranges[(token.interp_idx - 1) as usize];
        &self.interp_tokens[start as usize..end as usize]
    }
}
