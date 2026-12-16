//! Core domain types for MikuMikuNEXT: coordinate conversions, scene graph,
//! timeline keyframes, and `.mmnx` project schema.

pub mod coords;
pub mod project;
pub mod scene;
pub mod timeline;

pub use coords::{jolt_to_mmd_position, mmd_to_jolt_position, MMD_TO_METERS};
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
pub use timeline::{BezierCurve, FrameNumber};
