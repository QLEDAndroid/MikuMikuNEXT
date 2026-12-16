//! Error types for legacy MMD format parsing.

use thiserror::Error;

/// Errors produced by MMD format readers and writers.
///
/// All variants are recoverable: readers never panic on malformed input and
/// always report the failing field through `context`.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FormatError {
    #[error("unexpected end of file while reading {0}")]
    UnexpectedEof(&'static str),
    #[error("unsupported or invalid magic header")]
    InvalidHeader,
    #[error("invalid index size {0} (expected 1, 2, or 4)")]
    InvalidIndexSize(u8),
    #[error("invalid {context} value: {value}")]
    InvalidValue { context: &'static str, value: i64 },
    #[error("{what} count {count} exceeds limit {max}")]
    CountLimitExceeded {
        what: &'static str,
        count: u64,
        max: usize,
    },
    #[error("size overflow while reading {0}")]
    SizeOverflow(&'static str),
    #[error("invalid UTF-16LE string for {0}")]
    InvalidUtf16(&'static str),
    #[error("invalid UTF-8 string for {0}")]
    InvalidUtf8(&'static str),
    #[error("unsupported feature: {0}")]
    Unsupported(&'static str),
    #[error("{what} text is too long: {bytes} bytes (max {max})")]
    TextTooLong {
        what: &'static str,
        bytes: usize,
        max: usize,
    },
    #[error("text for {0} cannot be encoded as Shift-JIS")]
    UnencodableText(&'static str),
    #[error("malformed {0}")]
    Malformed(&'static str),
}

/// Convenient result alias for format operations.
pub type FormatResult<T> = Result<T, FormatError>;
