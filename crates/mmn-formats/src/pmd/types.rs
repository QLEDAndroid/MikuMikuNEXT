//! PMD data model.
//!
//! Field order follows the on-disk layout so the parser can consume these
//! structs directly. PMD predates PMX: every index is a fixed width and all
//! text is Shift-JIS, so names are decoded eagerly during parsing.

/// Magic bytes at the start of every PMD file.
pub const MAGIC: [u8; 3] = *b"Pmd";

/// The standard MMD PMD format version (`1.0`).
pub const VERSION: f32 = 1.0;

/// Fixed-width Shift-JIS field sizes used by the PMD layout.
pub const NAME_BYTES: usize = 20;
pub const COMMENT_BYTES: usize = 256;
pub const TEXTURE_BYTES: usize = 20;
pub const FRAME_NAME_BYTES: usize = 50;
pub const TOON_TEXTURE_BYTES: usize = 100;
pub const TOON_SLOT_COUNT: usize = 10;

/// PMD file header.
#[derive(Debug, Clone, PartialEq)]
pub struct PmdHeader {
    pub version: f32,
    pub name: String,
    pub comment: String,
}

/// A single vertex. `weight` is the normalized (0..=1) influence of
/// `bone_indices[0]`; `bone_indices[1] == u16::MAX` means the vertex is rigid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmdVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub bone_indices: [u16; 2],
    pub weight: f32,
    pub edge: u8,
}

impl PmdVertex {
    /// Second skinning bone, or `None` when the vertex is bound rigidly.
    pub fn secondary_bone(&self) -> Option<u16> {
        if self.bone_indices[1] == u16::MAX {
            None
        } else {
            Some(self.bone_indices[1])
        }
    }
}

/// A triangle material and the range of face indices it covers.
#[derive(Debug, Clone, PartialEq)]
pub struct PmdMaterial {
    pub diffuse: [f32; 4],
    pub specular: [f32; 3],
    pub shininess: f32,
    pub ambient: [f32; 3],
    /// Toon ramp slot; `-1` selects the texture-based fallback.
    pub toon_index: i8,
    pub edge: u8,
    /// Number of vertex indices (not triangles) assigned to this material.
    pub face_index_count: u32,
    pub texture: String,
}

/// A bone. `parent` and `tail` are optional because PMD encodes "none" as `-1`.
#[derive(Debug, Clone, PartialEq)]
pub struct PmdBone {
    pub name: String,
    pub parent: Option<u16>,
    pub tail: Option<u16>,
    /// Raw bone type: 0 = rotation, 1 = rotation + translation, 2 = IK.
    pub kind: u8,
    /// Index into the IK chain list, when this bone drives an IK chain.
    pub ik: Option<u16>,
    pub position: [f32; 3],
}

/// An IK chain definition.
#[derive(Debug, Clone, PartialEq)]
pub struct PmdIk {
    pub bone: u16,
    pub target: u16,
    pub iterations: u16,
    pub angle_limit: f32,
    pub links: Vec<u16>,
}

/// One vertex morph offset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmdMorphOffset {
    pub vertex: u32,
    pub offset: [f32; 3],
}

/// A vertex morph (blend shape).
#[derive(Debug, Clone, PartialEq)]
pub struct PmdMorph {
    pub name: String,
    /// Raw morph category (0 = base, 1 = eye, 2 = lip, 3..=7 = brows, 8 = other).
    pub kind: u8,
    pub offsets: Vec<PmdMorphOffset>,
}

/// A morph shown in the PMD morph panel.
#[derive(Debug, Clone, PartialEq)]
pub struct PmdBoneFrame {
    pub bone: Option<u16>,
    pub frame: u8,
}

/// Optional English translations stored at the end of the header block.
#[derive(Debug, Clone, PartialEq)]
pub struct PmdEnglish {
    pub name: String,
    pub comment: String,
    pub bone_names: Vec<String>,
    /// PMD stores translations for every morph *except* the base morph.
    pub morph_names: Vec<String>,
    pub frame_names: Vec<String>,
}

/// Rigid body definition (physics metadata).
#[derive(Debug, Clone, PartialEq)]
pub struct PmdRigidBody {
    pub name: String,
    pub bone: Option<u16>,
    pub group: u8,
    pub non_collision_mask: u16,
    pub shape: u8,
    pub size: [f32; 3],
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub mass: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub restitution: f32,
    pub friction: f32,
    pub mode: u8,
}

/// Joint (constraint) definition.
#[derive(Debug, Clone, PartialEq)]
pub struct PmdConstraint {
    pub name: String,
    pub rigid_body_a: u32,
    pub rigid_body_b: u32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub translation_min: [f32; 3],
    pub translation_max: [f32; 3],
    pub rotation_min: [f32; 3],
    pub rotation_max: [f32; 3],
    pub spring_position: [f32; 3],
    pub spring_rotation: [f32; 3],
}

/// Fully parsed PMD model.
#[derive(Debug, Clone, PartialEq)]
pub struct PmdModel {
    pub header: PmdHeader,
    pub vertices: Vec<PmdVertex>,
    /// Triangles wound clockwise (MMD's native handedness).
    pub faces: Vec<[u16; 3]>,
    pub materials: Vec<PmdMaterial>,
    pub bones: Vec<PmdBone>,
    pub iks: Vec<PmdIk>,
    pub morphs: Vec<PmdMorph>,
    pub morph_frames: Vec<u16>,
    pub bone_frame_names: Vec<String>,
    pub bone_frames: Vec<PmdBoneFrame>,
    pub english: Option<PmdEnglish>,
    pub toon_textures: Vec<String>,
    pub rigid_bodies: Vec<PmdRigidBody>,
    pub constraints: Vec<PmdConstraint>,
}

impl PmdModel {
    /// Total number of vertex indices covered by all materials.
    pub fn material_index_count(&self) -> u32 {
        self.materials.iter().map(|m| m.face_index_count).sum()
    }
}
