//! Core domain types for MikuMikuNEXT: coordinate conversions, scene graph,
//! timeline keyframes, and `.mmnx` project schema.

pub mod coords;
pub mod ik;
pub mod morph;
pub mod project;
pub mod scene;
pub mod skeleton;
pub mod timeline;

pub use coords::{jolt_to_mmd_position, mmd_to_jolt_position, MMD_TO_METERS};
pub use ik::{solve_all_ik, solve_fabrik_chain, solve_ik_chain, IkChain, IkLink};
pub use morph::{
    evaluate_morphs, BoneMorphOffset, GroupMorphOffset, MaterialMorphOffset, MaterialMorphOp,
    MaterialMorphValues, MorphDef, MorphEvalTarget, MorphKind, UvMorphOffset, VertexMorphOffset,
};
pub use project::ProjectMetadata;
pub use scene::AccessoryInstance;
pub use scene::BoneKeyframe;
pub use scene::BoneTrack;
pub use scene::CameraKeyframe;
pub use scene::CameraTrack;
pub use scene::LightState;
pub use scene::ModelInstance;
pub use scene::MorphKeyframe;
pub use scene::MorphTrack;
pub use scene::Scene;
pub use scene::SceneError;
pub use scene::MMNX_SCHEMA_VERSION;
pub use skeleton::{BoneDef, BoneInherit, BonePose, Skeleton, SkeletonError, SkeletonState};
pub use timeline::{BezierCurve, FrameNumber};
