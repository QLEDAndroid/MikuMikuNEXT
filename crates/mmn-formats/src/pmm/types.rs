//! Parsed structures for the flat-binary `.pmm` project format.
//!
//! MMD 9.32 writes `Polygon Movie maker 0002`, which stores the model bone and
//! morph name tables inline, so keyframes can be decoded without opening the
//! referenced `.pmd`/`.pmx`. Legacy `0001` projects only store a model name
//! table; their per-bone keyframes require the external model, so this reader
//! stops after the name table and reports the byte offset of the motion section.

/// PMM container version from the header (`0001` or `0002`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PmmVersion {
    V1,
    V2,
}

/// A decoded keyframe chain: the frame-0 key plus every key reachable through
/// the file's `next_index` linked list, in list order.
#[derive(Debug, Clone, PartialEq)]
pub struct PmmTrack<T> {
    pub initial: T,
    pub keys: Vec<T>,
}

/// One bone's keyframes.
#[derive(Debug, Clone, PartialEq)]
pub struct PmmBoneTrack {
    pub bone_name: String,
    pub keys: Vec<PmmBoneKey>,
}

/// One morph's keyframes.
#[derive(Debug, Clone, PartialEq)]
pub struct PmmMorphTrack {
    pub morph_name: String,
    pub keys: Vec<PmmMorphKey>,
}

/// A bone keyframe (58 bytes initial, 62 bytes additional).
#[derive(Debug, Clone, PartialEq)]
pub struct PmmBoneKey {
    pub data_index: Option<i32>,
    pub frame: i32,
    pub prev_index: i32,
    pub next_index: i32,
    /// Four bezier curves (`x1, x2, y1, y2` per axis) as raw PMM bytes.
    pub interpolation: [u8; 16],
    pub translation: [f32; 3],
    /// Quaternion `(x, y, z, w)`.
    pub rotation: [f32; 4],
    pub selected: bool,
    pub physics_disabled: bool,
}

/// A morph keyframe (17 bytes initial, 21 bytes additional).
#[derive(Debug, Clone, PartialEq)]
pub struct PmmMorphKey {
    pub data_index: Option<i32>,
    pub frame: i32,
    pub prev_index: i32,
    pub next_index: i32,
    pub weight: f32,
    pub selected: bool,
}

/// A camera keyframe (78 bytes initial, 82 bytes additional).
#[derive(Debug, Clone, PartialEq)]
pub struct PmmCameraKey {
    pub data_index: Option<i32>,
    pub frame: i32,
    pub prev_index: i32,
    pub next_index: i32,
    pub distance: f32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub follow_model_id: i32,
    pub follow_bone_index: i32,
    /// Six bezier curves (`x1, x2, y1, y2` per axis) as raw PMM bytes.
    pub interpolation: [u8; 24],
    pub orthographic: bool,
    pub fov: f32,
    pub selected: bool,
}

/// A light keyframe (37 bytes initial, 41 bytes additional).
#[derive(Debug, Clone, PartialEq)]
pub struct PmmLightKey {
    pub data_index: Option<i32>,
    pub frame: i32,
    pub prev_index: i32,
    pub next_index: i32,
    pub color: [f32; 3],
    pub direction: [f32; 3],
    pub selected: bool,
}

/// An accessory keyframe (51 bytes initial, 55 bytes additional).
#[derive(Debug, Clone, PartialEq)]
pub struct PmmAccessoryKey {
    pub data_index: Option<i32>,
    pub frame: i32,
    pub prev_index: i32,
    pub next_index: i32,
    /// Bit 0 is visibility; bits 1..7 are transparency percent (0..=100).
    pub visibility_and_transparency: u8,
    pub parent_model_id: i32,
    pub parent_bone_index: i32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: f32,
    pub shadow: bool,
    pub selected: bool,
}

/// A model block from a `0002` project.
#[derive(Debug, Clone, PartialEq)]
pub struct PmmModel {
    pub id: u8,
    pub name_jp: String,
    pub name_en: String,
    pub path: String,
    pub render_order: u8,
    pub visible: bool,
    pub selected_bone: i32,
    pub selected_morphs: [i32; 4],
    pub last_frame: i32,
    pub bone_tracks: Vec<PmmBoneTrack>,
    pub morph_tracks: Vec<PmmMorphTrack>,
}

/// An accessory block with its keyframe chain and current editor state.
#[derive(Debug, Clone, PartialEq)]
pub struct PmmAccessory {
    pub id: u8,
    pub name: String,
    pub path: String,
    pub render_order: u8,
    pub track: PmmTrack<PmmAccessoryKey>,
}

/// Current camera pose stored after the camera keyframe pool.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmmCameraState {
    pub position: [f32; 3],
    pub target: [f32; 3],
    pub rotation: [f32; 3],
    pub orthographic: bool,
}

/// Current light state stored after the light keyframe pool.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PmmLightState {
    pub color: [f32; 3],
    pub direction: [f32; 3],
}

/// Editor/playback/audio/background settings stored before the gravity section.
#[derive(Debug, Clone, PartialEq)]
pub struct PmmEditorSettings {
    pub current_frame: i32,
    pub timeline_hscroll_pos: i32,
    pub timeline_hscroll_len: i32,
    pub bone_op_mode: i32,
    pub camera_follow_mode: u8,
    pub play_repeat: bool,
    pub play_from_current: bool,
    pub play_start_frame: i32,
    pub play_end_frame: i32,
    pub audio_enabled: bool,
    pub audio_path: String,
    pub avi_x_offset: i32,
    pub avi_y_offset: i32,
    pub avi_scale: f32,
    pub avi_path: String,
    pub avi_status: i32,
    pub bg_img_x: i32,
    pub bg_img_y: i32,
    pub bg_img_scale: f32,
    pub bg_img_path: String,
    pub bg_img_enabled: bool,
    pub show_info: bool,
    pub show_grid: bool,
    pub show_ground_shadow: bool,
    pub fps_limit: f32,
    pub screen_capture_mode: i32,
    pub post_draw_start_pos: i32,
}

/// Header/settings plus every section this reader decodes.
#[derive(Debug, Clone, PartialEq)]
pub struct PmmProject {
    pub version: PmmVersion,
    pub view_width: u32,
    pub view_height: u32,
    /// Timeline/sidebar width stored in the header (not the FPS).
    pub frame_width: i32,
    pub edit_fov: f32,
    pub ui_flags: [bool; 6],
    pub selected_model_id: u8,
    pub models: Vec<PmmModel>,
    pub accessories: Vec<PmmAccessory>,
    pub camera: Option<PmmTrack<PmmCameraKey>>,
    pub camera_state: Option<PmmCameraState>,
    pub light: Option<PmmTrack<PmmLightKey>>,
    pub light_state: Option<PmmLightState>,
    pub editor: Option<PmmEditorSettings>,
    /// Byte offset directly after the last decoded section. For `0001` this is
    /// the start of per-model motion (which needs external model metadata).
    pub trailing_offset: usize,
}

impl PmmProject {
    /// Playback FPS from the editor settings, when present.
    pub fn fps(&self) -> Option<f32> {
        self.editor.as_ref().map(|editor| editor.fps_limit)
    }
}
