//! Core domain types for MikuMikuNEXT: coordinate conversions, scene graph,
//! timeline keyframes, and `.mmnx` project schema.

pub mod coords;
pub mod project;
pub mod timeline;

pub use coords::{mmd_to_jolt_position, jolt_to_mmd_position, MMD_TO_METERS};
pub use project::ProjectMetadata;
pub use timeline::{BezierCurve, FrameNumber};
