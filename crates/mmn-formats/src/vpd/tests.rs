//! Unit tests for the VPD reader and writer.

use super::*;
use crate::error::FormatError;
use crate::reader::Limits;
use encoding_rs::SHIFT_JIS;

fn sample_pose() -> VpdPose {
    VpdPose {
        model_name: "Miku".to_owned(),
        bones: vec![
            VpdBone {
                name: "center".to_owned(),
                position: [1.0, 2.0, 3.0],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
            VpdBone {
                name: "head".to_owned(),
                position: [-0.5, 12.25, 0.0],
                rotation: [0.1, 0.2, 0.3, 0.9],
            },
        ],
        morphs: vec![VpdMorph {
            name: "smile".to_owned(),
            weight: 0.75,
        }],
    }
}

fn encode(text: &str) -> Vec<u8> {
    let (bytes, _, had_errors) = SHIFT_JIS.encode(text);
    assert!(!had_errors);
    bytes.into_owned()
}

const VALID: &str = "Vocaloid Pose Data file\r\n\r\nMiku.osm;\r\n1;\r\n\
Bone0{center\r\n1,2,3;\r\n0,0,0,1;\r\n}\r\n";

#[test]
fn round_trips_all_sections() {
    let pose = sample_pose();
    let bytes = write(&pose).unwrap();
    let reparsed = parse(&bytes, &Limits::default()).unwrap();
    assert_eq!(reparsed, pose);
}

#[test]
fn parses_bom_and_comments() {
    let text = "Vocaloid Pose Data file\r\n\r\n// generated\r\nMiku.osm;\r\n1;\r\n\
Bone0{center // hip\r\n1,2,3;\r\n0,0,0,1;\r\n}\r\n";
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(&encode(text));
    let pose = parse(&bytes, &Limits::default()).unwrap();
    assert_eq!(pose.model_name, "Miku");
    assert_eq!(pose.bones.len(), 1);
    assert!(pose.morphs.is_empty());
}

#[test]
fn decodes_shift_jis_names() {
    // Shift-JIS bytes for "sentaa" (katakana reading of "center").
    let name: &[u8] = &[0x83, 0x5A, 0x83, 0x93, 0x83, 0x5E, 0x81, 0x5B];
    let mut text = Vec::new();
    text.extend_from_slice(b"Vocaloid Pose Data file\n\nMiku.osm;\n1;\nBone0{");
    text.extend_from_slice(name);
    text.extend_from_slice(b"\n0,0,0;\n0,0,0,1;\n}\n");
    let pose = parse(&text, &Limits::default()).unwrap();
    assert_eq!(pose.bones.len(), 1);
    let expected = crate::encoding::decode_shift_jis(name);
    assert_eq!(pose.bones[0].name, expected);
}

#[test]
fn parses_morph_only_pose() {
    let text = "Vocaloid Pose Data file\n\nMiku.osm;\n0;\nMorph0{smile\n0.5;\n}\n";
    let pose = parse(&encode(text), &Limits::default()).unwrap();
    assert!(pose.bones.is_empty());
    assert_eq!(pose.morphs.len(), 1);
    assert_eq!(pose.morphs[0].name, "smile");
    assert_eq!(pose.morphs[0].weight, 0.5);
}

#[test]
fn rejects_wrong_header() {
    let text = "Not a pose file\n\nMiku.osm;\n0;\n";
    assert_eq!(
        parse(&encode(text), &Limits::default()),
        Err(FormatError::InvalidHeader)
    );
}

#[test]
fn rejects_missing_closing_brace() {
    let text = "Vocaloid Pose Data file\n\nMiku.osm;\n1;\nBone0{center\n1,2,3;\n0,0,0,1;\n";
    assert!(matches!(
        parse(&encode(text), &Limits::default()),
        Err(FormatError::Malformed(_))
    ));
}

#[test]
fn rejects_bad_float() {
    let text = VALID.replace("1,2,3;", "1,nope,3;");
    assert!(matches!(
        parse(&encode(&text), &Limits::default()),
        Err(FormatError::Malformed("VPD bone position"))
    ));
}

#[test]
fn rejects_bone_count_mismatch() {
    let text = VALID.replace("1;\r\nBone0", "2;\r\nBone0");
    assert!(matches!(
        parse(&encode(&text), &Limits::default()),
        Err(FormatError::Malformed(_))
    ));
}

#[test]
fn rejects_unterminated_block_header() {
    let text = "Vocaloid Pose Data file\n\nMiku.osm;\n1;\nBone0center\n1,2,3;\n0,0,0,1;\n}\n";
    assert!(matches!(
        parse(&encode(text), &Limits::default()),
        Err(FormatError::Malformed("VPD bone block"))
    ));
}

#[test]
fn writer_rejects_structural_characters_in_names() {
    let mut pose = sample_pose();
    pose.bones[0].name = "bad{name".to_owned();
    assert_eq!(write(&pose), Err(FormatError::Malformed("VPD bone name")));
}

#[test]
fn writer_rejects_unencodable_text() {
    let mut pose = sample_pose();
    pose.model_name = "Miku!".to_owned();
    pose.bones[0].name = String::from('\u{1F600}');
    assert_eq!(write(&pose), Err(FormatError::UnencodableText("VPD text")));
}

#[test]
fn malformed_corpus_never_panics() {
    let seed = write(&sample_pose()).unwrap();
    crate::malformed::hammer("vpd", &seed, &|bytes| {
        let _ = parse(bytes, &Limits::default());
    });
}
