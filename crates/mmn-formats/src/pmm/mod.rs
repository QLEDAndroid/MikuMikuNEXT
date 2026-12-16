//! Flat-binary `.pmm` project reader (MMD 9.32 `Polygon Movie maker`).
//!
//! Decodes both header variants: `0002` projects are read through the model,
//! camera, light, accessory, and editor-settings sections; legacy `0001`
//! projects stop after the model name table because their per-bone keyframes
//! cannot be sized without the referenced `.pmd`/`.pmx` model.

mod reader;
mod types;

pub use reader::parse;
pub use types::PmmAccessory;
pub use types::PmmAccessoryKey;
pub use types::PmmBoneKey;
pub use types::PmmBoneTrack;
pub use types::PmmCameraKey;
pub use types::PmmCameraState;
pub use types::PmmEditorSettings;
pub use types::PmmLightKey;
pub use types::PmmLightState;
pub use types::PmmModel;
pub use types::PmmMorphKey;
pub use types::PmmMorphTrack;
pub use types::PmmProject;
pub use types::PmmTrack;
pub use types::PmmVersion;
