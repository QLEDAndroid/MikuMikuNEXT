//! DirectX `.x` mesh importer (text variants only).

mod reader;
mod types;

pub use reader::parse;
pub use types::{XFrame, XMaterial, XMesh, XModel, XSkin, XSkinHeader, XSkinWeights};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_parse_wrapper_roundtrips_sample() {
        let text = b"xof 0303txt 0032\nFrame Root {\nFrame Child {\n}\n}\n";
        let model = parse(text, &crate::reader::Limits::default()).unwrap();
        assert_eq!(model.frames.len(), 1);
        assert_eq!(model.frames[0].children.len(), 1);
    }
}
