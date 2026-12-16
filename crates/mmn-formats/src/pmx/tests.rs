//! Unit tests for the PMX reader.

use super::*;
use crate::error::FormatError;
use crate::reader::Limits;

fn push_u8(out: &mut Vec<u8>, value: u8) {
    out.push(value);
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_vec3(out: &mut Vec<u8>, values: [f32; 3]) {
    for value in values {
        push_f32(out, value);
    }
}

fn push_vec4(out: &mut Vec<u8>, values: [f32; 4]) {
    for value in values {
        push_f32(out, value);
    }
}

/// Length-prefixed PMX text in the requested encoding (0 = UTF-16LE, 1 = UTF-8).
fn push_text(out: &mut Vec<u8>, encoding: u8, text: &str) {
    if encoding == 1 {
        push_i32(out, text.len() as i32);
        out.extend_from_slice(text.as_bytes());
    } else {
        let units: Vec<u16> = text.encode_utf16().collect();
        push_i32(out, (units.len() * 2) as i32);
        for unit in units {
            push_u16(out, unit);
        }
    }
}

const SIZES: [u8; 6] = [1, 1, 1, 1, 1, 1];

fn push_header(out: &mut Vec<u8>, version: f32, encoding: u8, sizes: [u8; 6]) {
    out.extend_from_slice(&MAGIC);
    push_f32(out, version);
    push_u8(out, 8); // globals count
    push_u8(out, encoding);
    push_u8(out, 0); // extra UV count
    for size in sizes {
        push_u8(out, size);
    }
    push_text(out, encoding, "model");
    push_text(out, encoding, "Model");
    push_text(out, encoding, "comment");
    push_text(out, encoding, "Comment");
}

/// Header followed by zero counts for every 2.0 list (and soft bodies for 2.1).
fn minimal_pmx(version: f32) -> Vec<u8> {
    let mut out = Vec::new();
    push_header(&mut out, version, 0, SIZES);
    // vertices, faces, textures, materials, bones, morphs,
    // display frames, rigid bodies, joints.
    for _ in 0..9 {
        push_i32(&mut out, 0);
    }
    if (version - 2.1).abs() < 1e-3 {
        push_i32(&mut out, 0); // soft bodies
    }
    out
}

fn push_one_vertex(out: &mut Vec<u8>, deform_type: u8) {
    push_i32(out, 1); // vertex count
    push_vec3(out, [1.0, 2.0, 3.0]);
    push_vec3(out, [0.0, 1.0, 0.0]);
    push_f32(out, 0.25);
    push_f32(out, 0.75);
    push_u8(out, deform_type);
    if deform_type == 4 {
        // QDEF references four bones plus four weights.
        for _ in 0..4 {
            push_u8(out, 0);
        }
        for _ in 0..4 {
            push_f32(out, 0.25);
        }
    } else {
        push_u8(out, 0); // BDEF1 bone 0
    }
    push_f32(out, 1.0); // edge scale
}

#[test]
fn parses_minimal_pmx_2_0() {
    let bytes = minimal_pmx(2.0);
    let model = parse(&bytes, &Limits::default()).expect("minimal PMX should parse");

    assert_eq!(model.header.version, PmxVersion::V2_0);
    assert_eq!(model.header.globals.text_encoding, TextEncoding::Utf16Le);
    assert_eq!(model.header.name_local, "model");
    assert_eq!(model.header.name_universal, "Model");
    assert_eq!(model.header.comment_local, "comment");
    assert_eq!(model.header.comment_universal, "Comment");
    assert!(model.vertices.is_empty());
    assert!(model.faces.is_empty());
    assert!(model.textures.is_empty());
    assert!(model.materials.is_empty());
    assert!(model.bones.is_empty());
    assert!(model.morphs.is_empty());
    assert!(model.display_frames.is_empty());
    assert!(model.rigid_bodies.is_empty());
    assert!(model.joints.is_empty());
    assert!(model.soft_bodies.is_empty());
}

#[test]
fn parses_populated_pmx_2_0() {
    let mut out = Vec::new();
    push_header(&mut out, 2.0, 0, SIZES);

    push_one_vertex(&mut out, 0);

    push_i32(&mut out, 3); // face index count
    push_u8(&mut out, 0);
    push_u8(&mut out, 0);
    push_u8(&mut out, 0);

    push_i32(&mut out, 1); // textures
    push_text(&mut out, 0, "tex.png");

    push_i32(&mut out, 1); // materials
    push_text(&mut out, 0, "mat");
    push_text(&mut out, 0, "Mat");
    push_vec4(&mut out, [0.9, 0.8, 0.7, 1.0]);
    push_vec3(&mut out, [0.1, 0.2, 0.3]);
    push_f32(&mut out, 5.0);
    push_vec3(&mut out, [0.4, 0.5, 0.6]);
    push_u8(&mut out, 0x01);
    push_vec4(&mut out, [0.0, 0.0, 0.0, 1.0]);
    push_f32(&mut out, 1.0);
    push_u8(&mut out, 0); // texture index
    push_u8(&mut out, 0xFF); // environment = none
    push_u8(&mut out, 0); // environment mode
    push_u8(&mut out, 1); // internal toon
    push_u8(&mut out, 2);
    push_text(&mut out, 0, "memo");
    push_i32(&mut out, 3); // surface count

    push_i32(&mut out, 1); // bones
    push_text(&mut out, 0, "center");
    push_text(&mut out, 0, "Center");
    push_vec3(&mut out, [0.0, 1.0, 0.0]);
    push_u8(&mut out, 0xFF); // parent = none
    push_i32(&mut out, 0); // layer
    push_u16(&mut out, bone_flags::INDEXED_TAIL);
    push_u8(&mut out, 0); // tail bone

    push_i32(&mut out, 1); // morphs
    push_text(&mut out, 0, "smile");
    push_text(&mut out, 0, "Smile");
    push_u8(&mut out, 4); // panel
    push_u8(&mut out, 1); // vertex morph
    push_i32(&mut out, 1); // offset count
    push_u8(&mut out, 0); // vertex index
    push_vec3(&mut out, [0.0, 0.1, 0.0]);

    push_i32(&mut out, 1); // display frames
    push_text(&mut out, 0, "Root");
    push_text(&mut out, 0, "Root");
    push_u8(&mut out, 0); // not special
    push_i32(&mut out, 1); // item count
    push_u8(&mut out, 0); // bone item
    push_u8(&mut out, 0); // bone index

    push_i32(&mut out, 0); // rigid bodies
    push_i32(&mut out, 0); // joints

    let model = parse(&out, &Limits::default()).expect("populated PMX should parse");

    assert_eq!(model.vertices.len(), 1);
    assert_eq!(model.vertices[0].position, [1.0, 2.0, 3.0]);
    assert_eq!(model.vertices[0].uv, [0.25, 0.75]);
    assert_eq!(model.vertices[0].skin, PmxSkin::Bdef1 { bone: 0 });
    assert_eq!(model.faces, vec![[0, 0, 0]]);
    assert_eq!(model.textures, vec!["tex.png".to_string()]);

    assert_eq!(model.materials.len(), 1);
    assert_eq!(model.materials[0].texture, Some(0));
    assert_eq!(model.materials[0].environment, None);
    assert_eq!(model.materials[0].toon, PmxToon::Internal(2));
    assert_eq!(model.materials[0].surface_count, 3);

    assert_eq!(model.bones.len(), 1);
    assert_eq!(model.bones[0].parent, None);
    assert_eq!(model.bones[0].tail, PmxBoneTail::Bone(Some(0)));
    assert!(!model.bones[0].is_visible());

    assert_eq!(model.morphs.len(), 1);
    assert!(matches!(model.morphs[0].kind, PmxMorphKind::Vertex(_)));

    assert_eq!(model.display_frames.len(), 1);
    assert_eq!(model.display_frames[0].items, vec![PmxDisplayItem::Bone(0)]);
}

#[test]
fn parses_pmx_bone_indexed_tail_minus_one() {
    let mut out = Vec::new();
    push_header(&mut out, 2.0, 0, SIZES);
    push_i32(&mut out, 0); // vertices
    push_i32(&mut out, 0); // faces
    push_i32(&mut out, 0); // textures
    push_i32(&mut out, 0); // materials

    push_i32(&mut out, 1); // 1 bone
    push_text(&mut out, 0, "tail_none");
    push_text(&mut out, 0, "TailNone");
    push_vec3(&mut out, [0.0, 0.0, 0.0]);
    push_u8(&mut out, 0xFF); // parent = -1
    push_i32(&mut out, 0); // layer
    push_u16(&mut out, bone_flags::INDEXED_TAIL);
    push_u8(&mut out, 0xFF); // tail = -1

    push_i32(&mut out, 0); // morphs
    push_i32(&mut out, 0); // display frames
    push_i32(&mut out, 0); // rigid bodies
    push_i32(&mut out, 0); // joints

    let model = parse(&out, &Limits::default()).expect("parse bone with -1 tail");
    assert_eq!(model.bones.len(), 1);
    assert_eq!(model.bones[0].parent, None);
    assert_eq!(model.bones[0].tail, PmxBoneTail::Bone(None));
}

#[test]
fn parses_pmx_2_1_soft_body() {
    let mut out = Vec::new();
    push_header(&mut out, 2.1, 0, SIZES);
    for _ in 0..9 {
        push_i32(&mut out, 0); // empty 2.0 lists
    }

    push_i32(&mut out, 1); // soft bodies
    push_text(&mut out, 0, "soft");
    push_text(&mut out, 0, "Soft");
    push_u8(&mut out, 0); // shape
    push_u8(&mut out, 0xFF); // material = none
    push_u8(&mut out, 1); // group
    push_u16(&mut out, 0xFFFF); // non-collision mask
    push_u8(&mut out, 3); // flags
    push_i32(&mut out, 100); // b-link distance
    push_i32(&mut out, 4); // cluster count
    push_f32(&mut out, 2.5); // total mass
    push_f32(&mut out, 0.01); // margin
    push_i32(&mut out, 1); // aero model
    for _ in 0..12 {
        push_f32(&mut out, 0.5);
    }
    for _ in 0..6 {
        push_f32(&mut out, 0.25);
    }
    for _ in 0..4 {
        push_i32(&mut out, 7);
    }
    for _ in 0..3 {
        push_f32(&mut out, 0.75);
    }
    push_i32(&mut out, 0); // anchors
    push_i32(&mut out, 0); // pins

    let model = parse(&out, &Limits::default()).expect("2.1 soft body should parse");
    assert_eq!(model.header.version, PmxVersion::V2_1);
    assert_eq!(model.soft_bodies.len(), 1);
    let body = &model.soft_bodies[0];
    assert_eq!(body.name_local, "soft");
    assert_eq!(body.material, None);
    assert_eq!(body.config, [0.5; 12]);
    assert_eq!(body.iteration, [7; 4]);
    assert!(body.anchors.is_empty());
    assert!(body.pins.is_empty());
}

#[test]
fn rejects_bad_and_truncated_headers() {
    assert_eq!(
        parse(b"XXXX", &Limits::default()),
        Err(FormatError::InvalidHeader)
    );
    assert!(matches!(
        parse(b"PMX ", &Limits::default()),
        Err(FormatError::UnexpectedEof(_))
    ));

    let mut bad_version = Vec::new();
    push_header(&mut bad_version, 3.0, 0, SIZES);
    assert!(matches!(
        parse(&bad_version, &Limits::default()),
        Err(FormatError::Unsupported(_))
    ));
}

#[test]
fn rejects_invalid_globals_and_index_sizes() {
    let mut short_globals = Vec::new();
    short_globals.extend_from_slice(&MAGIC);
    push_f32(&mut short_globals, 2.0);
    push_u8(&mut short_globals, 7);
    assert!(matches!(
        parse(&short_globals, &Limits::default()),
        Err(FormatError::Malformed(_))
    ));

    let mut bad_encoding = Vec::new();
    push_header(&mut bad_encoding, 2.0, 2, SIZES);
    assert!(matches!(
        parse(&bad_encoding, &Limits::default()),
        Err(FormatError::InvalidValue { .. })
    ));

    let mut bad_size = Vec::new();
    push_header(&mut bad_size, 2.0, 0, [3, 1, 1, 1, 1, 1]);
    assert!(matches!(
        parse(&bad_size, &Limits::default()),
        Err(FormatError::InvalidIndexSize(3))
    ));
}

#[test]
fn rejects_negative_and_oversized_counts() {
    let mut negative = Vec::new();
    push_header(&mut negative, 2.0, 0, SIZES);
    push_i32(&mut negative, -1);
    assert!(matches!(
        parse(&negative, &Limits::default()),
        Err(FormatError::InvalidValue { .. })
    ));

    let mut oversized = Vec::new();
    push_header(&mut oversized, 2.0, 0, SIZES);
    push_i32(&mut oversized, 1);
    let limits = Limits {
        max_vertices: 0,
        ..Limits::default()
    };
    assert!(matches!(
        parse(&oversized, &limits),
        Err(FormatError::CountLimitExceeded { .. })
    ));
}

#[test]
fn rejects_out_of_range_face_index() {
    let mut out = Vec::new();
    push_header(&mut out, 2.0, 0, SIZES);
    push_i32(&mut out, 0); // no vertices
    push_i32(&mut out, 3); // one triangle
    push_u8(&mut out, 0);
    push_u8(&mut out, 0);
    push_u8(&mut out, 0);
    assert!(matches!(
        parse(&out, &Limits::default()),
        Err(FormatError::InvalidValue { .. })
    ));
}

#[test]
fn rejects_2_1_only_features_in_pmx_2_0() {
    let mut qdef = Vec::new();
    push_header(&mut qdef, 2.0, 0, SIZES);
    push_one_vertex(&mut qdef, 4);
    assert!(matches!(
        parse(&qdef, &Limits::default()),
        Err(FormatError::Unsupported(_))
    ));

    for morph_type in [9u8, 10u8] {
        let mut out = Vec::new();
        push_header(&mut out, 2.0, 0, SIZES);
        for _ in 0..5 {
            push_i32(&mut out, 0); // vertices..bones
        }
        push_i32(&mut out, 1); // morphs
        push_text(&mut out, 0, "m");
        push_text(&mut out, 0, "M");
        push_u8(&mut out, 4);
        push_u8(&mut out, morph_type);
        push_i32(&mut out, 0); // no offsets
        assert!(matches!(
            parse(&out, &Limits::default()),
            Err(FormatError::Unsupported(_))
        ));
    }
}

#[test]
fn malformed_corpus_never_panics() {
    for version in [2.0, 2.1] {
        crate::malformed::hammer("pmx", &minimal_pmx(version), &|bytes| {
            let _ = parse(bytes, &Limits::default());
        });
    }
}
