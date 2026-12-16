//! Unit tests for the PMD reader.

use super::*;
use crate::error::FormatError;
use crate::reader::Limits;

fn push_u8(out: &mut Vec<u8>, value: u8) {
    out.push(value);
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_i16(out: &mut Vec<u8>, value: i16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_vec2(out: &mut Vec<u8>, values: [f32; 2]) {
    for value in values {
        push_f32(out, value);
    }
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

/// Writes `text` into a fixed-width, NUL-padded field.
fn push_fixed(out: &mut Vec<u8>, text: &[u8], len: usize) {
    assert!(text.len() <= len);
    out.extend_from_slice(text);
    out.resize(out.len() + (len - text.len()), 0);
}

fn push_header(out: &mut Vec<u8>) {
    out.extend_from_slice(&MAGIC);
    push_f32(out, VERSION);
    push_fixed(out, b"model", NAME_BYTES);
    push_fixed(out, b"comment", COMMENT_BYTES);
}

/// Header plus one vertex, one triangle, one material, one bone, and no
/// optional sections.
fn minimal_pmd() -> Vec<u8> {
    let mut out = Vec::new();
    push_header(&mut out);

    push_u32(&mut out, 1); // vertices
    push_vec3(&mut out, [1.0, 2.0, 3.0]);
    push_vec3(&mut out, [0.0, 1.0, 0.0]);
    push_vec2(&mut out, [0.25, 0.75]);
    push_u16(&mut out, 0);
    push_u16(&mut out, u16::MAX);
    push_u8(&mut out, 50);
    push_u8(&mut out, 1);

    push_u32(&mut out, 3); // face indices
    for _ in 0..3 {
        push_u16(&mut out, 0);
    }

    push_u32(&mut out, 1); // materials
    push_vec4(&mut out, [1.0, 1.0, 1.0, 1.0]);
    push_f32(&mut out, 5.0);
    push_vec3(&mut out, [0.0, 0.0, 0.0]);
    push_vec3(&mut out, [0.5, 0.5, 0.5]);
    push_u8(&mut out, 0xFF); // toon index -1
    push_u8(&mut out, 1);
    push_u32(&mut out, 3); // face indices for this material
    push_fixed(&mut out, b"tex.bmp", TEXTURE_BYTES);

    push_u16(&mut out, 1); // bones
    push_fixed(&mut out, b"center", NAME_BYTES);
    push_i16(&mut out, -1);
    push_i16(&mut out, -1);
    push_u8(&mut out, 0);
    push_i16(&mut out, -1);
    push_vec3(&mut out, [0.0, 0.0, 0.0]);

    push_u16(&mut out, 0); // iks
    push_u16(&mut out, 0); // morphs
    push_u8(&mut out, 0); // morph frames
    push_u8(&mut out, 0); // bone frame names
    push_u32(&mut out, 0); // bone frames
    push_u8(&mut out, 0); // english

    for _ in 0..TOON_SLOT_COUNT {
        push_fixed(&mut out, b"", TOON_TEXTURE_BYTES);
    }
    push_u32(&mut out, 0); // rigid bodies
    push_u32(&mut out, 0); // constraints
    out
}

#[test]
fn parses_minimal_model() {
    let model = parse(&minimal_pmd(), &Limits::default()).unwrap();
    assert_eq!(model.header.version, VERSION);
    assert_eq!(model.header.name, "model");
    assert_eq!(model.header.comment, "comment");

    assert_eq!(model.vertices.len(), 1);
    let vertex = model.vertices[0];
    assert_eq!(vertex.position, [1.0, 2.0, 3.0]);
    assert_eq!(vertex.weight, 0.5);
    assert_eq!(vertex.secondary_bone(), None);

    assert_eq!(model.faces, vec![[0, 0, 0]]);
    assert_eq!(model.materials.len(), 1);
    assert_eq!(model.materials[0].toon_index, -1);
    assert_eq!(model.materials[0].texture, "tex.bmp");
    assert_eq!(model.materials[0].face_index_count, 3);

    assert_eq!(model.bones.len(), 1);
    assert_eq!(model.bones[0].parent, None);
    assert_eq!(model.bones[0].tail, None);
    assert_eq!(model.bones[0].ik, None);
    assert!(model.english.is_none());
    assert_eq!(model.toon_textures.len(), TOON_SLOT_COUNT);
    assert_eq!(model.material_index_count(), 3);
}

#[test]
fn decodes_english_section() {
    let mut out = Vec::new();
    push_header(&mut out);
    push_u32(&mut out, 0); // vertices
    push_u32(&mut out, 0); // faces
    push_u32(&mut out, 0); // materials
    push_u16(&mut out, 0); // bones
    push_u16(&mut out, 0); // iks
    push_u16(&mut out, 0); // morphs
    push_u8(&mut out, 0); // morph frames
    push_u8(&mut out, 0); // bone frame names
    push_u32(&mut out, 0); // bone frames
    push_u8(&mut out, 1); // english present
    push_fixed(&mut out, b"ModelEn", NAME_BYTES);
    push_fixed(&mut out, b"CommentEn", COMMENT_BYTES);
    for _ in 0..TOON_SLOT_COUNT {
        push_fixed(&mut out, b"", TOON_TEXTURE_BYTES);
    }
    push_u32(&mut out, 0);
    push_u32(&mut out, 0);

    let model = parse(&out, &Limits::default()).unwrap();
    let english = model.english.expect("english block");
    assert_eq!(english.name, "ModelEn");
    assert_eq!(english.comment, "CommentEn");
    assert!(english.bone_names.is_empty());
}

#[test]
fn rejects_bad_magic() {
    let mut bytes = minimal_pmd();
    bytes[0] = b'X';
    assert_eq!(
        parse(&bytes, &Limits::default()),
        Err(FormatError::InvalidHeader)
    );
}

#[test]
fn rejects_unsupported_version() {
    let mut bytes = minimal_pmd();
    bytes[3..7].copy_from_slice(&3.0f32.to_le_bytes());
    assert_eq!(
        parse(&bytes, &Limits::default()),
        Err(FormatError::Unsupported("PMD version"))
    );
}

#[test]
fn enforces_vertex_limit() {
    let limits = Limits {
        max_vertices: 0,
        ..Limits::default()
    };
    assert!(matches!(
        parse(&minimal_pmd(), &limits),
        Err(FormatError::CountLimitExceeded { .. })
    ));
}

#[test]
fn rejects_material_face_count_not_multiple_of_three() {
    let mut bytes = minimal_pmd();
    // Offset of the material face count:
    // header (283) + vertex block (42) + face block (10) + material prefix (50).
    const MATERIAL_FACE_COUNT: usize = 385;
    bytes[MATERIAL_FACE_COUNT..MATERIAL_FACE_COUNT + 4].copy_from_slice(&2u32.to_le_bytes());
    assert_eq!(
        parse(&bytes, &Limits::default()),
        Err(FormatError::Malformed("PMD material face count"))
    );
}

#[test]
fn truncation_is_reported_as_eof() {
    let bytes = minimal_pmd();
    let truncated = &bytes[..bytes.len() - 1];
    assert!(matches!(
        parse(truncated, &Limits::default()),
        Err(FormatError::UnexpectedEof(_))
    ));
}

#[test]
fn parses_and_writes_constraints() {
    let mut out = Vec::new();
    push_header(&mut out);
    push_u32(&mut out, 0); // vertices
    push_u32(&mut out, 0); // faces
    push_u32(&mut out, 0); // materials
    push_u16(&mut out, 0); // bones
    push_u16(&mut out, 0); // iks
    push_u16(&mut out, 0); // morphs
    push_u8(&mut out, 0); // morph frames
    push_u8(&mut out, 0); // bone frame names
    push_u32(&mut out, 0); // bone frames
    push_u8(&mut out, 0); // english
    for _ in 0..TOON_SLOT_COUNT {
        push_fixed(&mut out, b"", TOON_TEXTURE_BYTES);
    }
    push_u32(&mut out, 1); // rigid bodies
    push_fixed(&mut out, b"body", NAME_BYTES);
    push_i16(&mut out, -1); // bone
    push_u8(&mut out, 0); // group
    push_u16(&mut out, 0); // non-collision mask
    push_u8(&mut out, 0); // shape
    push_vec3(&mut out, [0.0; 3]); // size
    push_vec3(&mut out, [0.0; 3]); // position
    push_vec3(&mut out, [0.0; 3]); // rotation
    push_f32(&mut out, 1.0); // mass
    push_f32(&mut out, 0.5); // linear damping
    push_f32(&mut out, 0.5); // angular damping
    push_f32(&mut out, 0.0); // restitution
    push_f32(&mut out, 0.5); // friction
    push_u8(&mut out, 0); // mode
    push_u32(&mut out, 1); // constraints
    push_fixed(&mut out, b"joint", NAME_BYTES);
    push_u32(&mut out, 0); // body a
    push_u32(&mut out, 0); // body b
    for _ in 0..8 {
        push_vec3(&mut out, [0.0; 3]);
    }

    let model = parse(&out, &Limits::default()).unwrap();
    assert_eq!(model.rigid_bodies.len(), 1);
    assert_eq!(model.constraints.len(), 1);
    assert_eq!(model.constraints[0].rigid_body_a, 0);
    let bytes = write(&model).unwrap();
    let reparsed = parse(&bytes, &Limits::default()).unwrap();
    assert_eq!(reparsed, model);
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02X}"));
    }
    out
}

#[test]
fn writes_minimal_model_round_trip() {
    let model = parse(&minimal_pmd(), &Limits::default()).unwrap();
    let bytes = write(&model).unwrap();
    let reparsed = parse(&bytes, &Limits::default()).unwrap();
    assert_eq!(reparsed, model);
}

#[test]
fn writes_golden_vertex_block() {
    let model = parse(&minimal_pmd(), &Limits::default()).unwrap();
    let bytes = write(&model).unwrap();
    assert_eq!(bytes.len(), 1469);
    assert_eq!(
        to_hex(&bytes[283..325]),
        concat!(
            "01000000",
            "0000803F0000004000004040",
            "000000000000803F00000000",
            "0000803E0000403F",
            "0000FFFF",
            "3201",
        )
    );
}

#[test]
fn writes_golden_material_block_with_toon_ff() {
    let model = parse(&minimal_pmd(), &Limits::default()).unwrap();
    let bytes = write(&model).unwrap();
    assert_eq!(
        to_hex(&bytes[335..409]),
        concat!(
            "01000000",
            "0000803F0000803F0000803F0000803F",
            "0000A040",
            "000000000000000000000000",
            "0000003F0000003F0000003F",
            "FF01",
            "03000000",
            "7465782E626D70",
            "00000000000000000000000000",
        )
    );
}

#[test]
fn writer_rejects_mismatched_english_block() {
    let mut model = parse(&minimal_pmd(), &Limits::default()).unwrap();
    model.english = Some(PmdEnglish {
        name: "model".to_owned(),
        comment: String::new(),
        bone_names: Vec::new(),
        morph_names: Vec::new(),
        frame_names: Vec::new(),
    });
    assert_eq!(
        write(&model),
        Err(FormatError::Malformed("PMD english bone names"))
    );
}

#[test]
fn malformed_corpus_never_panics() {
    crate::malformed::hammer("pmd", &minimal_pmd(), &|bytes| {
        let _ = parse(bytes, &Limits::default());
    });
}

#[test]
fn parses_standard_pmd_v1_header_and_rejects_unsupported_version() {
    let mut bytes = minimal_pmd();
    // Standard MMD PMD 1.0 header bytes (`Pmd` + `1.0f32` LE = 0x3F800000).
    assert_eq!(&bytes[..7], &[0x50, 0x6D, 0x64, 0x00, 0x00, 0x80, 0x3F]);
    let model = parse(&bytes, &Limits::default()).unwrap();
    assert!((model.header.version - 1.0).abs() < 1e-6);

    bytes[3..7].copy_from_slice(&2.0f32.to_le_bytes());
    assert_eq!(
        parse(&bytes, &Limits::default()),
        Err(FormatError::Unsupported("PMD version"))
    );
}

#[test]
fn parses_one_based_bone_frame_index_and_ffff_rigid_body_bone() {
    let mut out = Vec::new();
    push_header(&mut out);
    push_u32(&mut out, 0); // vertices
    push_u32(&mut out, 0); // faces
    push_u32(&mut out, 0); // materials
    push_u16(&mut out, 1); // bones
    push_fixed(&mut out, b"center", NAME_BYTES);
    push_i16(&mut out, -1);
    push_i16(&mut out, -1);
    push_u8(&mut out, 0);
    push_i16(&mut out, -1);
    push_vec3(&mut out, [0.0, 0.0, 0.0]);
    push_u16(&mut out, 0); // iks
    push_u16(&mut out, 0); // morphs
    push_u8(&mut out, 0); // morph frames

    // 1 bone frame name -> valid 1-based bone_disp_frame_index == 1.
    push_u8(&mut out, 1);
    push_fixed(&mut out, b"Body", FRAME_NAME_BYTES);
    push_u32(&mut out, 1); // bone_disp_count
    push_u16(&mut out, 0); // bone index
    push_u8(&mut out, 1); // bone_disp_frame_index == bone_disp_name_count

    push_u8(&mut out, 0); // english
    for _ in 0..TOON_SLOT_COUNT {
        push_fixed(&mut out, b"", TOON_TEXTURE_BYTES);
    }

    // 1 rigid body with bone_index = 0xFFFF (unassigned / world).
    push_u32(&mut out, 1);
    push_fixed(&mut out, b"world_rb", NAME_BYTES);
    push_u16(&mut out, u16::MAX); // 0xFFFF -> None
    push_u8(&mut out, 0);
    push_u16(&mut out, 0xFFFF);
    push_u8(&mut out, 0);
    push_vec3(&mut out, [1.0, 1.0, 1.0]);
    push_vec3(&mut out, [0.0, 0.0, 0.0]);
    push_vec3(&mut out, [0.0, 0.0, 0.0]);
    push_f32(&mut out, 1.0);
    push_f32(&mut out, 0.1);
    push_f32(&mut out, 0.1);
    push_f32(&mut out, 0.0);
    push_f32(&mut out, 0.5);
    push_u8(&mut out, 0);
    push_u32(&mut out, 0); // constraints

    let model = parse(&out, &Limits::default()).unwrap();
    assert_eq!(model.bone_frames[0].frame, 1);
    assert_eq!(model.rigid_bodies[0].bone, None);

    let bytes = write(&model).unwrap();
    let reparsed = parse(&bytes, &Limits::default()).unwrap();
    assert_eq!(reparsed, model);
}
