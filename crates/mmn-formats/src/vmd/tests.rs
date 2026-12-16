//! Unit tests for the VMD reader and writer.

use super::*;
use crate::error::FormatError;
use crate::reader::Limits;

fn sample_model() -> VmdModel {
    let mut bone_interp = [0u8; 64];
    bone_interp[0] = 20;
    bone_interp[1] = 107;
    let mut camera_interp = [0u8; 24];
    camera_interp[0] = 20;
    camera_interp[1] = 107;

    VmdModel {
        model_name: "Miku".to_owned(),
        bone_frames: vec![VmdBoneFrame {
            name: "center".to_owned(),
            frame: 0,
            position: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            interpolation: bone_interp,
        }],
        morph_frames: vec![VmdMorphFrame {
            name: "smile".to_owned(),
            frame: 10,
            weight: 0.75,
        }],
        camera_frames: vec![VmdCameraFrame {
            frame: 5,
            distance: -30.0,
            position: [0.0, 10.0, 0.0],
            rotation: [0.1, 0.2, 0.3],
            interpolation: camera_interp,
            fov: 30,
            perspective: 1,
        }],
        light_frames: vec![VmdLightFrame {
            frame: 0,
            color: [0.6, 0.6, 0.6],
            position: [0.0, 1.0, 0.0],
        }],
        self_shadow_frames: vec![VmdSelfShadowFrame {
            frame: 0,
            mode: 1,
            distance: 0.0001,
        }],
        ik_frames: vec![VmdIkFrame {
            frame: 0,
            display: true,
            ik_states: vec![VmdIkState {
                name: "leg_L_ik".to_owned(),
                enabled: true,
            }],
        }],
    }
}

#[test]
fn round_trips_all_sections() {
    let model = sample_model();
    let bytes = write(&model).unwrap();
    let reparsed = parse(&bytes, &Limits::default()).unwrap();
    assert_eq!(reparsed, model);
}

#[test]
fn writes_documented_frame_sizes() {
    let model = sample_model();
    let bytes = write(&model).unwrap();
    // 50-byte header + 5 fixed blocks + one Show/IK block.
    assert_eq!(bytes.len(), 50 + 115 + 27 + 65 + 32 + 13 + 34);
    // Bone block starts after header + count and is exactly 111 bytes.
    assert_eq!(&bytes[50..54], &1u32.to_le_bytes());
    assert_eq!(BONE_FRAME_BYTES, 111);
    assert_eq!(MORPH_FRAME_BYTES, 23);
    assert_eq!(CAMERA_FRAME_BYTES, 61);
    assert_eq!(LIGHT_FRAME_BYTES, 28);
    assert_eq!(SELF_SHADOW_FRAME_BYTES, 9);
}

#[test]
fn accepts_missing_optional_trailing_sections() {
    let model = sample_model();
    let bytes = write(&model).unwrap();
    // Drop the trailing Show/IK section; older exports omit it entirely.
    let truncated = &bytes[..bytes.len() - 34];
    let parsed = parse(truncated, &Limits::default()).unwrap();
    assert!(parsed.ik_frames.is_empty());
}

#[test]
fn rejects_truncated_bone_frame() {
    let model = sample_model();
    let bytes = write(&model).unwrap();
    let truncated = &bytes[..60];
    assert!(matches!(
        parse(truncated, &Limits::default()),
        Err(FormatError::UnexpectedEof(_))
    ));
}

#[test]
fn rejects_oversized_counts_before_allocating() {
    let limits = Limits {
        max_keyframes: 0,
        ..Limits::default()
    };
    let bytes = write(&sample_model()).unwrap();
    assert!(matches!(
        parse(&bytes, &limits),
        Err(FormatError::CountLimitExceeded { .. })
    ));
}

#[test]
fn rejects_bad_signature() {
    let mut bytes = write(&sample_model()).unwrap();
    bytes[0] = b'X';
    assert_eq!(
        parse(&bytes, &Limits::default()),
        Err(FormatError::InvalidHeader)
    );
}

#[test]
fn rejects_legacy_vmd_version() {
    let mut bytes = write(&sample_model()).unwrap();
    bytes[..30].fill(0);
    bytes[..25].copy_from_slice(b"Vocaloid Motion Data file");
    assert_eq!(
        parse(&bytes, &Limits::default()),
        Err(FormatError::Unsupported("VMD version"))
    );
}

#[test]
fn malformed_corpus_never_panics() {
    let seed = write(&sample_model()).unwrap();
    crate::malformed::hammer("vmd", &seed, &|bytes| {
        let _ = parse(bytes, &Limits::default());
    });
}
