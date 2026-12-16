//! Versioned `.mmnx` scene document (JSON) shared by the UI, CLI, and exporters.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::project::ProjectMetadata;

/// Schema version written by this crate. Documents with a different version are rejected.
pub const MMNX_SCHEMA_VERSION: u32 = 1;

/// A single bone keyframe in model-local MMD coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoneKeyframe {
    pub frame: u32,
    pub translation: [f32; 3],
    /// Quaternion `(x, y, z, w)`.
    pub rotation: [f32; 4],
}

impl Default for BoneKeyframe {
    fn default() -> Self {
        Self {
            frame: 0,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

/// Keyframes for one bone of a model instance.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BoneTrack {
    pub bone_name: String,
    pub keyframes: Vec<BoneKeyframe>,
}

/// A single morph (blend-shape) keyframe.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct MorphKeyframe {
    pub frame: u32,
    pub weight: f32,
}

/// Keyframes for one morph of a model instance.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MorphTrack {
    pub morph_name: String,
    pub keyframes: Vec<MorphKeyframe>,
}

/// A single camera keyframe.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CameraKeyframe {
    pub frame: u32,
    pub distance: f32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub fov: f32,
    pub orthographic: bool,
}

impl Default for CameraKeyframe {
    fn default() -> Self {
        Self {
            frame: 0,
            distance: 45.0,
            position: [0.0, 10.0, -45.0],
            rotation: [0.0; 3],
            fov: 30.0,
            orthographic: false,
        }
    }
}

/// Camera animation for the whole scene.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CameraTrack {
    pub keyframes: Vec<CameraKeyframe>,
}

/// Current scene lighting.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LightState {
    pub color: [f32; 3],
    pub direction: [f32; 3],
}

impl Default for LightState {
    fn default() -> Self {
        Self {
            color: [1.0, 1.0, 1.0],
            direction: [-0.5, -0.5, 0.0],
        }
    }
}

/// A PMD/PMX model placed in the scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelInstance {
    pub id: u32,
    pub name: String,
    pub path: String,
    pub visible: bool,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: [f32; 3],
    pub bone_tracks: Vec<BoneTrack>,
    pub morph_tracks: Vec<MorphTrack>,
}

impl Default for ModelInstance {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            path: String::new(),
            visible: true,
            position: [0.0; 3],
            rotation: [0.0; 3],
            scale: [1.0; 3],
            bone_tracks: Vec::new(),
            morph_tracks: Vec::new(),
        }
    }
}

/// A `.x` accessory placed in the scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccessoryInstance {
    pub id: u32,
    pub name: String,
    pub path: String,
    pub visible: bool,
    /// Model this accessory is parented to, if any.
    pub parent_model: Option<u32>,
    /// Bone index inside the parent model, if any.
    pub parent_bone: Option<u32>,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: f32,
}

impl Default for AccessoryInstance {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            path: String::new(),
            visible: true,
            parent_model: None,
            parent_bone: None,
            position: [0.0; 3],
            rotation: [0.0; 3],
            scale: 1.0,
        }
    }
}

/// Root `.mmnx` scene: project metadata plus every placed instance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub schema_version: u32,
    pub metadata: ProjectMetadata,
    pub models: Vec<ModelInstance>,
    pub accessories: Vec<AccessoryInstance>,
    pub camera: CameraTrack,
    pub light: LightState,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new(ProjectMetadata::default())
    }
}

/// Errors produced while encoding or decoding an `.mmnx` scene.
#[derive(Debug)]
pub enum SceneError {
    Io(std::io::Error),
    Json(serde_json::Error),
    UnsupportedVersion(u32),
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "scene I/O error: {err}"),
            Self::Json(err) => write!(f, "scene JSON error: {err}"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported .mmnx schema version {version}")
            }
        }
    }
}

impl std::error::Error for SceneError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Json(err) => Some(err),
            Self::UnsupportedVersion(_) => None,
        }
    }
}

impl From<std::io::Error> for SceneError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<serde_json::Error> for SceneError {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

impl Scene {
    /// Creates an empty scene with the current schema version.
    pub fn new(metadata: ProjectMetadata) -> Self {
        Self {
            schema_version: MMNX_SCHEMA_VERSION,
            metadata,
            models: Vec::new(),
            accessories: Vec::new(),
            camera: CameraTrack::default(),
            light: LightState::default(),
        }
    }

    /// Serializes the scene to pretty-printed JSON.
    pub fn to_json_string(&self) -> Result<String, SceneError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Decodes a scene, rejecting unknown or older schema versions.
    pub fn from_json_str(text: &str) -> Result<Self, SceneError> {
        let scene: Self = serde_json::from_str(text)?;
        scene.validate()?;
        Ok(scene)
    }

    /// Writes the scene to an `.mmnx` file.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), SceneError> {
        std::fs::write(path, self.to_json_string()?)?;
        Ok(())
    }

    /// Reads a scene from an `.mmnx` file and validates its schema version.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, SceneError> {
        Self::from_json_str(&std::fs::read_to_string(path)?)
    }

    fn validate(&self) -> Result<(), SceneError> {
        if self.schema_version == MMNX_SCHEMA_VERSION {
            Ok(())
        } else {
            Err(SceneError::UnsupportedVersion(self.schema_version))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_scene() -> Scene {
        let mut scene = Scene::new(ProjectMetadata {
            schema_version: 1,
            title: "Sample".to_string(),
            fps: 60.0,
            physics_substeps_hz: 120,
        });

        let mut model = ModelInstance {
            id: 1,
            name: "Miku".to_string(),
            path: "Model/Miku.pmx".to_string(),
            position: [0.0, 12.5, -3.0],
            ..ModelInstance::default()
        };
        model.bone_tracks.push(BoneTrack {
            bone_name: "center".to_string(),
            keyframes: vec![
                BoneKeyframe::default(),
                BoneKeyframe {
                    frame: 30,
                    translation: [1.0, 2.0, 3.0],
                    rotation: [0.0, 0.3826834, 0.0, 0.9238795],
                },
            ],
        });
        model.morph_tracks.push(MorphTrack {
            morph_name: "blink".to_string(),
            keyframes: vec![MorphKeyframe {
                frame: 15,
                weight: 0.5,
            }],
        });
        scene.models.push(model);

        scene.accessories.push(AccessoryInstance {
            id: 0,
            name: "Clip".to_string(),
            path: "Accessory/clip.x".to_string(),
            parent_model: Some(1),
            parent_bone: Some(0),
            position: [0.0, 1.0, 0.0],
            scale: 1.5,
            ..AccessoryInstance::default()
        });

        scene.camera.keyframes.push(CameraKeyframe {
            frame: 0,
            distance: 40.0,
            position: [0.0, 10.0, -40.0],
            rotation: [10.0, 0.0, 0.0],
            fov: 45.0,
            orthographic: false,
        });

        scene.light = LightState {
            color: [1.0, 0.9, 0.8],
            direction: [-0.3, -0.7, 0.0],
        };

        scene
    }

    #[test]
    fn roundtrips_scene_json() {
        let scene = sample_scene();
        let json = scene.to_json_string().unwrap();
        assert!(json.contains("\"schema_version\": 1"));
        let restored = Scene::from_json_str(&json).unwrap();
        assert_eq!(restored, scene);
        assert_eq!(restored.schema_version, MMNX_SCHEMA_VERSION);
        assert_eq!(restored.models[0].bone_tracks[0].keyframes.len(), 2);
        assert_eq!(restored.models[0].morph_tracks[0].keyframes[0].weight, 0.5);
        assert_eq!(restored.accessories[0].parent_model, Some(1));
        assert_eq!(restored.camera.keyframes[0].fov, 45.0);
    }

    #[test]
    fn default_scene_is_empty_and_current_version() {
        let scene = Scene::default();
        assert_eq!(scene.schema_version, MMNX_SCHEMA_VERSION);
        assert!(scene.models.is_empty());
        assert!(scene.accessories.is_empty());
        assert!(scene.camera.keyframes.is_empty());
        assert_eq!(scene.light, LightState::default());
    }

    #[test]
    fn saves_and_loads_from_disk() {
        let path = std::env::temp_dir().join(format!("mmnx-scene-{}.json", std::process::id()));
        let scene = sample_scene();
        scene.save(&path).unwrap();
        let restored = Scene::load(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(restored, scene);
    }

    #[test]
    fn rejects_unsupported_schema_version() {
        let mut scene = sample_scene();
        scene.schema_version = MMNX_SCHEMA_VERSION + 1;
        let json = serde_json::to_string(&scene).unwrap();
        assert!(matches!(
            Scene::from_json_str(&json),
            Err(SceneError::UnsupportedVersion(version)) if version == MMNX_SCHEMA_VERSION + 1
        ));
    }

    #[test]
    fn rejects_malformed_json() {
        assert!(matches!(
            Scene::from_json_str("{ not valid json"),
            Err(SceneError::Json(_))
        ));
    }
}
