//! VPD writer.
//!
//! Emits the Shift-JIS text layout consumed by MMD. Float values use Rust's
//! shortest round-trip formatting so parsing the result restores the original
//! values exactly.

use encoding_rs::SHIFT_JIS;

use crate::error::{FormatError, FormatResult};

use super::types::*;

/// Serializes a VPD pose to Shift-JIS bytes.
pub fn write(pose: &VpdPose) -> FormatResult<Vec<u8>> {
    let mut out = String::new();
    out.push_str(HEADER);
    out.push_str("\r\n\r\n");
    validate_line_field(&pose.model_name, "VPD model name")?;
    out.push_str(&pose.model_name);
    if !pose.model_name.ends_with(MODEL_SUFFIX) {
        out.push_str(MODEL_SUFFIX);
    }
    out.push_str(";\r\n");
    out.push_str(&pose.bones.len().to_string());
    out.push_str(";\r\n");

    for (index, bone) in pose.bones.iter().enumerate() {
        validate_name(&bone.name, "VPD bone name")?;
        validate_finite(&bone.position, "VPD bone position")?;
        validate_finite(&bone.rotation, "VPD bone rotation")?;
        out.push_str(&format!("Bone{index}{{{}\r\n", bone.name));
        push_values(&mut out, &bone.position);
        push_values(&mut out, &bone.rotation);
        out.push_str("}\r\n");
    }

    for (index, morph) in pose.morphs.iter().enumerate() {
        validate_name(&morph.name, "VPD morph name")?;
        if !morph.weight.is_finite() {
            return Err(FormatError::Malformed("VPD morph weight"));
        }
        out.push_str(&format!("Morph{index}{{{}\r\n", morph.name));
        push_values(&mut out, &[morph.weight]);
        out.push_str("}\r\n");
    }

    let (encoded, _, had_errors) = SHIFT_JIS.encode(&out);
    if had_errors {
        return Err(FormatError::UnencodableText("VPD text"));
    }
    Ok(encoded.into_owned())
}

impl VpdPose {
    /// Serializes this pose to VPD bytes.
    pub fn write(&self) -> FormatResult<Vec<u8>> {
        write(self)
    }
}

fn validate_name(name: &str, what: &'static str) -> FormatResult<()> {
    let structural = name
        .chars()
        .any(|ch| matches!(ch, '\r' | '\n' | '{' | '}' | ';' | '/'));
    if name.is_empty() || name.trim() != name || structural {
        return Err(FormatError::Malformed(what));
    }
    Ok(())
}

fn validate_line_field(text: &str, what: &'static str) -> FormatResult<()> {
    if text.is_empty() || text.chars().any(|ch| matches!(ch, '\r' | '\n' | ';')) {
        return Err(FormatError::Malformed(what));
    }
    Ok(())
}

fn validate_finite(values: &[f32], what: &'static str) -> FormatResult<()> {
    if values.iter().any(|value| !value.is_finite()) {
        return Err(FormatError::Malformed(what));
    }
    Ok(())
}

fn push_values(out: &mut String, values: &[f32]) {
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&value.to_string());
    }
    out.push_str(";\r\n");
}
