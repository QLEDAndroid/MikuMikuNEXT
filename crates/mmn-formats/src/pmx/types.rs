//! PMX 2.0/2.1 data model.
//!
//! Field order follows the on-disk format so the parser and writer can consume
//! these structs directly. Bone, morph, and material references that PMX allows
//! to be `-1` are stored as `Option<u32>`; everything else is a validated slot
//! index.

use crate::reader::TextEncoding;

/// Magic bytes at the start of every PMX file.
pub const MAGIC: [u8; 4] = *b"PMX ";

/// Bone flag bits defined by the PMX 2.0/2.1 specification.
pub mod bone_flags {
    pub const INDEXED_TAIL: u16 = 0x0001;
    pub const ROTATABLE: u16 = 0x0002;
    pub const TRANSLATABLE: u16 = 0x0004;
    pub const VISIBLE: u16 = 0x0008;
    pub const ENABLED: u16 = 0x0010;
    pub const IK: u16 = 0x0020;
    pub const LOCAL_INHERIT: u16 = 0x0080;
    pub const INHERIT_ROTATION: u16 = 0x0100;
    pub const INHERIT_TRANSLATION: u16 = 0x0200;
    pub const FIXED_AXIS: u16 = 0x0400;
    pub const LOCAL_AXIS: u16 = 0x0800;
    pub const DEFORM_AFTER_PHYSICS: u16 = 0x1000;
    pub const EXTERNAL_PARENT: u16 = 0x2000;
}

/// Supported PMX file versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PmxVersion {
    V2_0,
    V2_1,
}

impl PmxVersion {
    /// Version as written to disk.
    pub fn as_f32(self) -> f32 {
        match self {
            Self::V2_0 => 2.0,
            Self::V2_1 => 2.1,
        }
    }

    /// Returns `true` for PMX 2.1 files, which add QDEF, flip/impulse morphs,
    /// extra joint types, and soft bodies.
    pub fn is_2_1(self) -> bool {
        matches!(self, Self::V2_1)
    }
}

/// Element widths for every index type used by a PMX file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PmxIndexSizes {
    pub vertex: u8,
    pub texture: u8,
    pub material: u8,
    pub bone: u8,
    pub morph: u8,
    pub rigid_body: u8,
}

/// Global header flags shared by the whole model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PmxGlobals {
    pub text_encoding: TextEncoding,
    pub extra_uv_count: u8,
    pub index_sizes: PmxIndexSizes,
}

/// PMX header, including the four model-level strings.
#[derive(Debug, Clone, PartialEq)]
pub struct PmxHeader {
    pub version: PmxVersion,
    pub globals: PmxGlobals,
    pub name_local: String,
    pub name_universal: String,
    pub comment_local: String,
    pub comment_universal: String,
}

/// Vertex skinning weights.
#[derive(Debug, Clone, PartialEq)]
pub enum PmxSkin {
    Bdef1 {
        bone: u32,
    },
    Bdef2 {
        bones: [u32; 2],
        weight: f32,
    },
    Bdef4 {
        bones: [u32; 4],
        weights: [f32; 4],
    },
    Sdef {
        bones: [u32; 2],
        weight: f32,
        c: [f32; 3],
        r0: [f32; 3],
        r1: [f32; 3],
    },
    Qdef {
        bones: [u32; 4],
        weights: [f32; 4],
    },
}

/// A single vertex with its morphable attributes.
#[derive(Debug, Clone, PartialEq)]
pub struct PmxVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub extra_uvs: Vec<[f32; 4]>,
    pub skin: PmxSkin,
    pub edge_scale: f32,
}

/// How a bone points at its tail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PmxBoneTail {
    Bone(Option<u32>),
    Offset([f32; 3]),
}

/// Rotation/translation inheritance from another bone (groove deform).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmxInherit {
    pub parent: Option<u32>,
    pub weight: f32,
}

/// Local axis orientation used by physics and IK.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmxLocalAxis {
    pub x: [f32; 3],
    pub z: [f32; 3],
}

/// One IK chain link.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmxIkLink {
    pub bone: u32,
    pub limits: Option<[[f32; 3]; 2]>,
}

/// IK chain attached to a bone.
#[derive(Debug, Clone, PartialEq)]
pub struct PmxIk {
    pub target: Option<u32>,
    pub loop_count: i32,
    pub limit_radians: f32,
    pub links: Vec<PmxIkLink>,
}

/// A bone and its optional deform extensions.
#[derive(Debug, Clone, PartialEq)]
pub struct PmxBone {
    pub name_local: String,
    pub name_universal: String,
    pub position: [f32; 3],
    pub parent: Option<u32>,
    pub layer: i32,
    pub flags: u16,
    pub tail: PmxBoneTail,
    pub inherit: Option<PmxInherit>,
    pub fixed_axis: Option<[f32; 3]>,
    pub local_axis: Option<PmxLocalAxis>,
    pub external_parent_key: Option<i32>,
    pub ik: Option<PmxIk>,
}

impl PmxBone {
    pub fn is_visible(&self) -> bool {
        self.flags & bone_flags::VISIBLE != 0
    }

    pub fn is_ik(&self) -> bool {
        self.flags & bone_flags::IK != 0
    }

    /// True when the bone deforms after the physics simulation (PMX flag
    /// `0x1000`), i.e. it belongs to the after-physics layer.
    pub fn deform_after_physics(&self) -> bool {
        self.flags & bone_flags::DEFORM_AFTER_PHYSICS != 0
    }

    pub fn has_external_parent(&self) -> bool {
        self.flags & bone_flags::EXTERNAL_PARENT != 0
    }
}

/// Toon texture selection for a material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PmxToon {
    Texture(Option<u32>),
    Internal(u8),
}

/// Material flags (bitfield from the PMX specification).
#[derive(Debug, Clone, PartialEq)]
pub struct PmxMaterial {
    pub name_local: String,
    pub name_universal: String,
    pub diffuse: [f32; 4],
    pub specular: [f32; 3],
    pub specularity: f32,
    pub ambient: [f32; 3],
    pub flags: u8,
    pub edge_color: [f32; 4],
    pub edge_scale: f32,
    pub texture: Option<u32>,
    pub environment: Option<u32>,
    pub environment_mode: u8,
    pub toon: PmxToon,
    pub memo: String,
    pub surface_count: u32,
}

/// Group and flip morph offset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmxGroupMorphOffset {
    pub morph: u32,
    pub weight: f32,
}

/// Vertex morph offset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmxVertexMorphOffset {
    pub vertex: u32,
    pub offset: [f32; 3],
}

/// Bone morph offset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmxBoneMorphOffset {
    pub bone: u32,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
}

/// UV or extra-UV morph offset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmxUvMorphOffset {
    pub vertex: u32,
    pub offset: [f32; 4],
}

/// Material morph offset. `material == None` means "all materials".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmxMaterialMorphOffset {
    pub material: Option<u32>,
    pub operation: u8,
    pub diffuse: [f32; 4],
    pub specular: [f32; 3],
    pub specularity: f32,
    pub ambient: [f32; 3],
    pub edge_color: [f32; 4],
    pub edge_scale: f32,
    pub texture_tint: [f32; 4],
    pub environment_tint: [f32; 4],
    pub toon_tint: [f32; 4],
}

/// Impulse (physics) morph offset, PMX 2.1 only.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmxImpulseMorphOffset {
    pub rigid_body: u32,
    pub local: bool,
    pub velocity: [f32; 3],
    pub torque: [f32; 3],
}

/// Morph payload, keyed by the on-disk morph type.
#[derive(Debug, Clone, PartialEq)]
pub enum PmxMorphKind {
    Group(Vec<PmxGroupMorphOffset>),
    Flip(Vec<PmxGroupMorphOffset>),
    Vertex(Vec<PmxVertexMorphOffset>),
    Bone(Vec<PmxBoneMorphOffset>),
    Uv(Vec<PmxUvMorphOffset>),
    UvExt1(Vec<PmxUvMorphOffset>),
    UvExt2(Vec<PmxUvMorphOffset>),
    UvExt3(Vec<PmxUvMorphOffset>),
    UvExt4(Vec<PmxUvMorphOffset>),
    Material(Vec<PmxMaterialMorphOffset>),
    Impulse(Vec<PmxImpulseMorphOffset>),
}

/// A morph with its display panel and offsets.
#[derive(Debug, Clone, PartialEq)]
pub struct PmxMorph {
    pub name_local: String,
    pub name_universal: String,
    pub panel: u8,
    pub kind: PmxMorphKind,
}

/// Display-frame entry (bone or morph).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PmxDisplayItem {
    Bone(u32),
    Morph(u32),
}

/// A morph/bone display frame shown in MMD's UI.
#[derive(Debug, Clone, PartialEq)]
pub struct PmxDisplayFrame {
    pub name_local: String,
    pub name_universal: String,
    pub special: bool,
    pub items: Vec<PmxDisplayItem>,
}

/// Rigid body shape ids from the PMX specification.
pub const RIGID_BODY_SHAPE_SPHERE: u8 = 0;
pub const RIGID_BODY_SHAPE_BOX: u8 = 1;
pub const RIGID_BODY_SHAPE_CAPSULE: u8 = 2;

/// Rigid body definition (physics metadata).
#[derive(Debug, Clone, PartialEq)]
pub struct PmxRigidBody {
    pub name_local: String,
    pub name_universal: String,
    pub bone: Option<u32>,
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
pub struct PmxJoint {
    pub name_local: String,
    pub name_universal: String,
    pub joint_type: u8,
    pub rigid_body_a: u32,
    pub rigid_body_b: u32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub position_min: [f32; 3],
    pub position_max: [f32; 3],
    pub rotation_min: [f32; 3],
    pub rotation_max: [f32; 3],
    pub position_spring: [f32; 3],
    pub rotation_spring: [f32; 3],
}

/// Soft body anchor pinned to a rigid body and a mesh vertex.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PmxSoftBodyAnchor {
    pub rigid_body: u32,
    pub vertex: u32,
    pub near_mode: u8,
}

/// PMX 2.1 soft body definition.
#[derive(Debug, Clone, PartialEq)]
pub struct PmxSoftBody {
    pub name_local: String,
    pub name_universal: String,
    pub shape: u8,
    pub material: Option<u32>,
    pub group: u8,
    pub non_collision_mask: u16,
    pub flags: u8,
    pub b_link_distance: i32,
    pub cluster_count: i32,
    pub total_mass: f32,
    pub margin: f32,
    pub aero_model: i32,
    pub config: [f32; 12],
    pub cluster: [f32; 6],
    pub iteration: [i32; 4],
    pub material_stiffness: [f32; 3],
    pub anchors: Vec<PmxSoftBodyAnchor>,
    pub pins: Vec<u32>,
}

/// Fully parsed PMX model.
#[derive(Debug, Clone, PartialEq)]
pub struct PmxModel {
    pub header: PmxHeader,
    pub vertices: Vec<PmxVertex>,
    pub faces: Vec<[u32; 3]>,
    pub textures: Vec<String>,
    pub materials: Vec<PmxMaterial>,
    pub bones: Vec<PmxBone>,
    pub morphs: Vec<PmxMorph>,
    pub display_frames: Vec<PmxDisplayFrame>,
    pub rigid_bodies: Vec<PmxRigidBody>,
    pub joints: Vec<PmxJoint>,
    /// Empty for PMX 2.0.
    pub soft_bodies: Vec<PmxSoftBody>,
}
