//! VMD data model.
//!
//! VMD 2.0 is a sequence of count-prefixed blocks. Names are fixed-width
//! Shift-JIS fields and interpolation curves are stored as raw bytes so the
//! writer can round-trip them without lossy conversion.

/// Fixed VMD header width.
pub const HEADER_BYTES: usize = 30;
/// Magic prefix for VMD 2.0.
pub const SIGNATURE: &[u8] = b"Vocaloid Motion Data 0002";
/// Model name field width.
pub const MODEL_NAME_BYTES: usize = 20;
/// Bone/morph name field width.
pub const BONE_NAME_BYTES: usize = 15;
/// IK state name field width.
pub const IK_NAME_BYTES: usize = 20;

/// Serialized size of one bone keyframe.
pub const BONE_FRAME_BYTES: usize = 111;
/// Serialized size of one morph keyframe.
pub const MORPH_FRAME_BYTES: usize = 23;
/// Serialized size of one camera keyframe.
pub const CAMERA_FRAME_BYTES: usize = 61;
/// Serialized size of one light keyframe.
pub const LIGHT_FRAME_BYTES: usize = 28;
/// Serialized size of one self-shadow keyframe.
pub const SELF_SHADOW_FRAME_BYTES: usize = 9;
/// Serialized size of the fixed part of an IK/property frame.
pub const IK_FRAME_HEADER_BYTES: usize = 9;
/// Serialized size of one IK state entry.
pub const IK_STATE_BYTES: usize = 21;

/// One bone keyframe.
#[derive(Debug, Clone, PartialEq)]
pub struct VmdBoneFrame {
    pub name: String,
    pub frame: u32,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    /// Raw 64-byte interpolation grid from the file.
    pub interpolation: [u8; 64],
}

/// One morph keyframe.
#[derive(Debug, Clone, PartialEq)]
pub struct VmdMorphFrame {
    pub name: String,
    pub frame: u32,
    pub weight: f32,
}

/// One camera keyframe.
#[derive(Debug, Clone, PartialEq)]
pub struct VmdCameraFrame {
    pub frame: u32,
    pub distance: f32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    /// Raw 24-byte interpolation grid from the file.
    pub interpolation: [u8; 24],
    pub fov: u32,
    /// 0 = orthographic, 1 = perspective.
    pub perspective: u8,
}

/// One light keyframe.
#[derive(Debug, Clone, PartialEq)]
pub struct VmdLightFrame {
    pub frame: u32,
    pub color: [f32; 3],
    pub position: [f32; 3],
}

/// One self-shadow keyframe.
#[derive(Debug, Clone, PartialEq)]
pub struct VmdSelfShadowFrame {
    pub frame: u32,
    pub mode: u8,
    pub distance: f32,
}

/// One IK/visibility state entry.
#[derive(Debug, Clone, PartialEq)]
pub struct VmdIkState {
    pub name: String,
    pub enabled: bool,
}

/// One IK display frame.
#[derive(Debug, Clone, PartialEq)]
pub struct VmdIkFrame {
    pub frame: u32,
    pub display: bool,
    pub ik_states: Vec<VmdIkState>,
}

/// Fully parsed VMD 2.0 motion.
#[derive(Debug, Clone, PartialEq)]
pub struct VmdModel {
    pub model_name: String,
    pub bone_frames: Vec<VmdBoneFrame>,
    pub morph_frames: Vec<VmdMorphFrame>,
    pub camera_frames: Vec<VmdCameraFrame>,
    pub light_frames: Vec<VmdLightFrame>,
    pub self_shadow_frames: Vec<VmdSelfShadowFrame>,
    /// Optional trailing Show/IK section. Its `display` flag is also the model
    /// visibility flag; VMD 2.0 stores both in this single section.
    pub ik_frames: Vec<VmdIkFrame>,
}
