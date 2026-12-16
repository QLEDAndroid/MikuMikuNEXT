//! VPD (Vocaloid Pose Data) reader.
//!
//! VPD is a Shift-JIS text format. The parser works on trimmed lines, skips
//! blank lines and `//` comments, and rejects truncated or malformed blocks
//! instead of panicking.

mod types;
mod writer;

#[cfg(test)]
mod tests;

pub use types::*;
pub use writer::write;

use crate::encoding::decode_shift_jis;
use crate::error::{FormatError, FormatResult};
use crate::reader::Limits;

/// Parses a VPD pose from `bytes`.
pub fn parse(bytes: &[u8], limits: &Limits) -> FormatResult<VpdPose> {
    if bytes.len() > limits.max_file_bytes {
        return Err(FormatError::CountLimitExceeded {
            what: "file bytes",
            count: bytes.len() as u64,
            max: limits.max_file_bytes,
        });
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(bytes);
    let text = decode_shift_jis(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let lines = meaningful_lines(text);
    let mut cursor = 0;

    let header = next_line(&lines, &mut cursor, "VPD header")?;
    if header != HEADER {
        return Err(FormatError::InvalidHeader);
    }

    let model_line = next_line(&lines, &mut cursor, "VPD model line")?;
    let model_name = strip_semicolon(model_line, "VPD model line")?;
    let model_name = model_name
        .strip_suffix(MODEL_SUFFIX)
        .unwrap_or(model_name)
        .to_owned();

    let count_line = next_line(&lines, &mut cursor, "VPD bone count")?;
    let count_body = strip_semicolon(count_line, "VPD bone count")?;
    let bone_count = count_body
        .parse::<usize>()
        .map_err(|_| FormatError::Malformed("VPD bone count"))?;
    if bone_count > limits.max_bones {
        return Err(FormatError::CountLimitExceeded {
            what: "VPD bones",
            count: bone_count as u64,
            max: limits.max_bones,
        });
    }
    if bone_count > lines.len() {
        return Err(FormatError::Malformed("VPD bone count"));
    }

    let mut bones = Vec::with_capacity(bone_count);
    for _ in 0..bone_count {
        let block = next_line(&lines, &mut cursor, "VPD bone block")?;
        let name = parse_block_header(block, "Bone", "VPD bone block")?;
        let position_line = next_line(&lines, &mut cursor, "VPD bone position")?;
        let position = parse_values(position_line, 3, "VPD bone position")?;
        let rotation_line = next_line(&lines, &mut cursor, "VPD bone rotation")?;
        let rotation = parse_values(rotation_line, 4, "VPD bone rotation")?;
        expect_close(next_line(&lines, &mut cursor, "VPD bone close")?)?;
        bones.push(VpdBone {
            name,
            position: [position[0], position[1], position[2]],
            rotation: [rotation[0], rotation[1], rotation[2], rotation[3]],
        });
    }

    let mut morphs = Vec::new();
    while cursor < lines.len() {
        let block = next_line(&lines, &mut cursor, "VPD morph block")?;
        let name = parse_block_header(block, "Morph", "VPD morph block")?;
        if morphs.len() >= limits.max_morphs {
            return Err(FormatError::CountLimitExceeded {
                what: "VPD morphs",
                count: morphs.len() as u64 + 1,
                max: limits.max_morphs,
            });
        }
        let weight_line = next_line(&lines, &mut cursor, "VPD morph weight")?;
        let weight = parse_values(weight_line, 1, "VPD morph weight")?;
        expect_close(next_line(&lines, &mut cursor, "VPD morph close")?)?;
        morphs.push(VpdMorph {
            name,
            weight: weight[0],
        });
    }

    Ok(VpdPose {
        model_name,
        bones,
        morphs,
    })
}

/// Splits the text into trimmed, comment-free, non-empty lines.
fn meaningful_lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).trim())
        .map(strip_comment)
        .filter(|line| !line.is_empty())
        .collect()
}

fn strip_comment(line: &str) -> &str {
    match line.find("//") {
        Some(index) => line[..index].trim(),
        None => line,
    }
}

fn next_line<'a>(
    lines: &[&'a str],
    cursor: &mut usize,
    what: &'static str,
) -> FormatResult<&'a str> {
    let line = lines
        .get(*cursor)
        .copied()
        .ok_or(FormatError::Malformed(what))?;
    *cursor += 1;
    Ok(line)
}

fn strip_semicolon<'a>(line: &'a str, what: &'static str) -> FormatResult<&'a str> {
    line.strip_suffix(';')
        .map(str::trim)
        .ok_or(FormatError::Malformed(what))
}

fn parse_block_header(line: &str, keyword: &str, what: &'static str) -> FormatResult<String> {
    let rest = line
        .strip_prefix(keyword)
        .ok_or(FormatError::Malformed(what))?;
    let (index, name) = rest.split_once('{').ok_or(FormatError::Malformed(what))?;
    let name = name.trim();
    if index.is_empty() || !index.bytes().all(|byte| byte.is_ascii_digit()) || name.is_empty() {
        return Err(FormatError::Malformed(what));
    }
    Ok(name.to_owned())
}

fn parse_values(line: &str, count: usize, what: &'static str) -> FormatResult<Vec<f32>> {
    let body = strip_semicolon(line, what)?;
    let mut values = Vec::with_capacity(count);
    for part in body.split(',') {
        let value = part
            .trim()
            .parse::<f32>()
            .map_err(|_| FormatError::Malformed(what))?;
        if !value.is_finite() {
            return Err(FormatError::Malformed(what));
        }
        values.push(value);
    }
    if values.len() != count {
        return Err(FormatError::Malformed(what));
    }
    Ok(values)
}

fn expect_close(line: &str) -> FormatResult<()> {
    if line != "}" {
        return Err(FormatError::Malformed("VPD block close"));
    }
    Ok(())
}
