//! VPD pose data model.
//!
//! VPD is a Shift-JIS text format: a header, the source model name, a bone
//! count, then one block per posed bone followed by optional morph blocks.

/// First line of every VPD file.
pub const HEADER: &str = "Vocaloid Pose Data file";
/// Suffix appended to the source model name.
pub const MODEL_SUFFIX: &str = ".osm";

/// One posed bone.
#[derive(Debug, Clone, PartialEq)]
pub struct VpdBone {
    pub name: String,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
}

/// One morph weight.
#[derive(Debug, Clone, PartialEq)]
pub struct VpdMorph {
    pub name: String,
    pub weight: f32,
}

/// Fully parsed VPD pose.
#[derive(Debug, Clone, PartialEq)]
pub struct VpdPose {
    pub model_name: String,
    pub bones: Vec<VpdBone>,
    pub morphs: Vec<VpdMorph>,
}
