//! Legacy MMD format parsers/writers (`.pmx`, `.pmd`, `.vmd`, `.vpd`, `.x`, `.pmm`).
//!
//! Readers operate on `&[u8]` through [`reader::SafeReader`] and never panic on
//! malformed input; every length is validated against [`reader::Limits`].

pub mod encoding;
pub mod error;
#[cfg(test)]
mod malformed;
pub mod pmd;
pub mod pmm;
pub mod pmx;
pub mod reader;
pub mod vmd;
pub mod vpd;
pub mod writer;
pub mod x;

pub use error::{FormatError, FormatResult};
pub use reader::{Limits, SafeReader, TextEncoding};

/// Detected legacy asset family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MmdAssetKind {
    Pmx,
    Pmd,
    Vmd,
    Vpd,
    Pmm,
    DirectXMesh,
    Unknown,
}

/// Detects an MMD asset kind from its leading magic bytes.
pub fn detect_magic(bytes: &[u8]) -> MmdAssetKind {
    if bytes.starts_with(b"PMX ") {
        MmdAssetKind::Pmx
    } else if bytes.starts_with(b"Pmd") {
        MmdAssetKind::Pmd
    } else if bytes.starts_with(b"Vocaloid Motion Data") {
        MmdAssetKind::Vmd
    } else if bytes.starts_with(b"Vocaloid Pose Data file") {
        MmdAssetKind::Vpd
    } else if bytes.starts_with(b"Polygon Movie maker") {
        MmdAssetKind::Pmm
    } else if bytes.starts_with(b"xof ") {
        MmdAssetKind::DirectXMesh
    } else {
        MmdAssetKind::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_core_mmd_headers() {
        assert_eq!(detect_magic(b"PMX \x00\x00\x00@"), MmdAssetKind::Pmx);
        assert_eq!(
            detect_magic(b"Vocaloid Motion Data 0002"),
            MmdAssetKind::Vmd
        );
        assert_eq!(detect_magic(b"Polygon Movie maker 0002"), MmdAssetKind::Pmm);
        assert_eq!(detect_magic(b"xof 0303txt 0032"), MmdAssetKind::DirectXMesh);
    }
}
