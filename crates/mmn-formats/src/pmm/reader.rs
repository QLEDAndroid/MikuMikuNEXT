//! Bounds-checked reader for the flat-binary `.pmm` project format.

use crate::error::{FormatError, FormatResult};
use crate::reader::{Limits, SafeReader};

use super::types::PmmAccessory;
use super::types::PmmAccessoryKey;
use super::types::PmmBoneKey;
use super::types::PmmBoneTrack;
use super::types::PmmCameraKey;
use super::types::PmmCameraState;
use super::types::PmmEditorSettings;
use super::types::PmmLightKey;
use super::types::PmmLightState;
use super::types::PmmModel;
use super::types::PmmMorphKey;
use super::types::PmmMorphTrack;
use super::types::PmmProject;
use super::types::PmmTrack;
use super::types::PmmVersion;

const HEADER_BYTES: usize = 30;
const MAGIC: &[u8] = b"Polygon Movie maker ";
const NAME_BYTES: usize = 20;
const PATH_BYTES: usize = 256;
const ACCESSORY_NAME_BYTES: usize = 100;

/// Parses a `.pmm` project.
///
/// `0002` projects are decoded through the editor settings. `0001` projects
/// stop after the model name table because their per-bone keyframes cannot be
/// sized without the referenced `.pmd`/`.pmx` model.
pub fn parse(bytes: &[u8], limits: &Limits) -> FormatResult<PmmProject> {
    if bytes.len() < HEADER_BYTES {
        return Err(FormatError::UnexpectedEof("pmm header"));
    }
    let version = detect_version(&bytes[..HEADER_BYTES])?;
    let mut reader = SafeReader::new(bytes, limits)?;
    reader.skip(HEADER_BYTES, "pmm header")?;

    let view_width = read_nonneg_i32(&mut reader, "pmm view width")? as u32;
    let view_height = read_nonneg_i32(&mut reader, "pmm view height")? as u32;
    let frame_width = reader.read_i32("pmm frame width")?;
    let edit_fov = reader.read_f32("pmm edit fov")?;
    if !edit_fov.is_finite() {
        return Err(FormatError::InvalidValue {
            context: "pmm edit fov",
            value: 0,
        });
    }
    let mut ui_flags = [false; 6];
    for flag in &mut ui_flags {
        *flag = reader.read_u8("pmm ui flag")? != 0;
    }
    let selected_model_id = reader.read_u8("pmm selected model id")?;
    let model_count = usize::from(reader.read_u8("pmm model count")?);
    if model_count > limits.max_models {
        return Err(FormatError::CountLimitExceeded {
            what: "pmm models",
            count: model_count as u64,
            max: limits.max_models,
        });
    }

    let mut project = PmmProject {
        version,
        view_width,
        view_height,
        frame_width,
        edit_fov,
        ui_flags,
        selected_model_id,
        models: Vec::with_capacity(reader.bounded_capacity(model_count)),
        accessories: Vec::new(),
        camera: None,
        camera_state: None,
        light: None,
        light_state: None,
        editor: None,
        trailing_offset: reader.position(),
    };

    match version {
        PmmVersion::V1 => parse_v1_models(&mut reader, &mut project, model_count)?,
        PmmVersion::V2 => parse_v2(&mut reader, limits, &mut project, model_count)?,
    }

    project.trailing_offset = reader.position();
    Ok(project)
}

fn detect_version(header: &[u8]) -> FormatResult<PmmVersion> {
    let signature = header
        .windows(MAGIC.len())
        .position(|window| window == MAGIC)
        .ok_or(FormatError::InvalidHeader)?;
    let version_at = signature + MAGIC.len();
    match header.get(version_at..version_at + 4) {
        Some(b"0001") => Ok(PmmVersion::V1),
        Some(b"0002") => Ok(PmmVersion::V2),
        _ => Err(FormatError::Unsupported("pmm version")),
    }
}

fn parse_v1_models(
    reader: &mut SafeReader<'_>,
    project: &mut PmmProject,
    model_count: usize,
) -> FormatResult<()> {
    for index in 0..model_count {
        let name = reader.read_fixed_sjis(NAME_BYTES, "pmm model name")?;
        project.models.push(PmmModel {
            id: index as u8,
            name_jp: name,
            name_en: String::new(),
            path: String::new(),
            render_order: index as u8,
            visible: true,
            selected_bone: 0,
            selected_morphs: [0; 4],
            last_frame: 0,
            bone_tracks: Vec::new(),
            morph_tracks: Vec::new(),
        });
    }
    Ok(())
}

fn parse_v2(
    reader: &mut SafeReader<'_>,
    limits: &Limits,
    project: &mut PmmProject,
    model_count: usize,
) -> FormatResult<()> {
    for _ in 0..model_count {
        project.models.push(parse_model(reader, limits)?);
    }

    let camera = read_camera_key(reader, false)?;
    let extra_camera = read_extra_keys(reader, limits, "pmm camera keyframes", |r| {
        read_camera_key(r, true)
    })?;
    let camera_keys = resolve_chain(
        camera.clone(),
        camera.next_index,
        &extra_camera,
        |key| key.next_index,
        "pmm camera chain",
    )?;
    project.camera = Some(PmmTrack {
        initial: camera,
        keys: camera_keys,
    });
    project.camera_state = Some(read_camera_state(reader)?);

    let light = read_light_key(reader, false)?;
    let extra_light = read_extra_keys(reader, limits, "pmm light keyframes", |r| {
        read_light_key(r, true)
    })?;
    let light_keys = resolve_chain(
        light.clone(),
        light.next_index,
        &extra_light,
        |key| key.next_index,
        "pmm light chain",
    )?;
    project.light = Some(PmmTrack {
        initial: light,
        keys: light_keys,
    });
    project.light_state = Some(read_light_state(reader)?);

    parse_accessories(reader, limits, project)?;
    project.editor = Some(read_editor_settings(reader)?);
    Ok(())
}

fn parse_model(reader: &mut SafeReader<'_>, limits: &Limits) -> FormatResult<PmmModel> {
    let id = reader.read_u8("pmm model id")?;
    let name_jp = read_vstring(reader, limits.max_string_bytes, "pmm model name jp")?;
    let name_en = read_vstring(reader, limits.max_string_bytes, "pmm model name en")?;
    let path = reader.read_fixed_sjis(PATH_BYTES, "pmm model path")?;
    let _unknown = reader.read_u8("pmm model unknown")?;

    let bone_count = reader.read_count(limits.max_bones, "pmm bones")?;
    let mut bone_names = Vec::with_capacity(reader.bounded_capacity(bone_count));
    for _ in 0..bone_count {
        bone_names.push(read_vstring(
            reader,
            limits.max_string_bytes,
            "pmm bone name",
        )?);
    }

    let morph_count = reader.read_count(limits.max_morphs, "pmm morphs")?;
    let mut morph_names = Vec::with_capacity(reader.bounded_capacity(morph_count));
    for _ in 0..morph_count {
        morph_names.push(read_vstring(
            reader,
            limits.max_string_bytes,
            "pmm morph name",
        )?);
    }

    let ik_count = reader.read_count(limits.max_bones, "pmm ik bones")?;
    for _ in 0..ik_count {
        reader.read_i32("pmm ik bone index")?;
    }
    let op_count = reader.read_count(limits.max_bones, "pmm outside parents")?;
    for _ in 0..op_count {
        reader.read_i32("pmm outside parent index")?;
    }

    let render_order = reader.read_u8("pmm render order")?;
    let visible = reader.read_u8("pmm model visible")? != 0;
    let selected_bone = reader.read_i32("pmm selected bone")?;
    let selected_morphs = [
        reader.read_i32("pmm selected morph")?,
        reader.read_i32("pmm selected morph")?,
        reader.read_i32("pmm selected morph")?,
        reader.read_i32("pmm selected morph")?,
    ];
    let display_frame_count = usize::from(reader.read_u8("pmm display frames")?);
    reader.skip(display_frame_count, "pmm display frame flags")?;
    let _vert_scroll = reader.read_i32("pmm vert scroll")?;
    let last_frame = reader.read_i32("pmm last frame")?;

    let initial_bones = read_initial_bones(reader, bone_count)?;
    let extra_bones = read_extra_keys(reader, limits, "pmm bone keyframes", |r| {
        read_bone_key(r, true)
    })?;
    let mut bone_tracks = Vec::with_capacity(reader.bounded_capacity(bone_count));
    for (name, initial) in bone_names.into_iter().zip(initial_bones) {
        let keys = resolve_chain(
            initial.clone(),
            initial.next_index,
            &extra_bones,
            |key| key.next_index,
            "pmm bone chain",
        )?;
        bone_tracks.push(PmmBoneTrack {
            bone_name: name,
            keys,
        });
    }

    let initial_morphs = read_initial_morphs(reader, morph_count)?;
    let extra_morphs = read_extra_keys(reader, limits, "pmm morph keyframes", |r| {
        read_morph_key(r, true)
    })?;
    let mut morph_tracks = Vec::with_capacity(reader.bounded_capacity(morph_count));
    for (name, initial) in morph_names.into_iter().zip(initial_morphs) {
        let keys = resolve_chain(
            initial.clone(),
            initial.next_index,
            &extra_morphs,
            |key| key.next_index,
            "pmm morph chain",
        )?;
        morph_tracks.push(PmmMorphTrack {
            morph_name: name,
            keys,
        });
    }

    skip_display_keyframes(reader, limits, ik_count, op_count)?;
    skip_model_editor_state(reader, bone_count, morph_count, ik_count, op_count)?;

    Ok(PmmModel {
        id,
        name_jp,
        name_en,
        path,
        render_order,
        visible,
        selected_bone,
        selected_morphs,
        last_frame,
        bone_tracks,
        morph_tracks,
    })
}

fn parse_accessories(
    reader: &mut SafeReader<'_>,
    limits: &Limits,
    project: &mut PmmProject,
) -> FormatResult<()> {
    let _selected = reader.read_u8("pmm selected accessory")?;
    let _scroll = reader.read_i32("pmm accessory scroll")?;
    let count = usize::from(reader.read_u8("pmm accessory count")?);
    if count > limits.max_models {
        return Err(FormatError::CountLimitExceeded {
            what: "pmm accessories",
            count: count as u64,
            max: limits.max_models,
        });
    }
    for _ in 0..count {
        reader.skip(ACCESSORY_NAME_BYTES, "pmm accessory name table")?;
    }

    for _ in 0..count {
        let id = reader.read_u8("pmm accessory id")?;
        let name = reader.read_fixed_sjis(ACCESSORY_NAME_BYTES, "pmm accessory name")?;
        let path = reader.read_fixed_sjis(PATH_BYTES, "pmm accessory path")?;
        let render_order = reader.read_u8("pmm accessory render order")?;

        let initial = read_accessory_key(reader, false)?;
        let extra = read_extra_keys(reader, limits, "pmm accessory keyframes", |r| {
            read_accessory_key(r, true)
        })?;
        let keys = resolve_chain(
            initial.clone(),
            initial.next_index,
            &extra,
            |key| key.next_index,
            "pmm accessory chain",
        )?;
        project.accessories.push(PmmAccessory {
            id,
            name,
            path,
            render_order,
            track: PmmTrack { initial, keys },
        });

        reader.skip(39, "pmm accessory current state")?;
    }
    Ok(())
}

fn read_editor_settings(reader: &mut SafeReader<'_>) -> FormatResult<PmmEditorSettings> {
    Ok(PmmEditorSettings {
        current_frame: reader.read_i32("pmm current frame")?,
        timeline_hscroll_pos: reader.read_i32("pmm timeline hscroll")?,
        timeline_hscroll_len: reader.read_i32("pmm timeline hscroll length")?,
        bone_op_mode: reader.read_i32("pmm bone op mode")?,
        camera_follow_mode: reader.read_u8("pmm camera follow mode")?,
        play_repeat: reader.read_u8("pmm play repeat")? != 0,
        play_from_current: reader.read_u8("pmm play from current")? != 0,
        play_start_frame: reader.read_i32("pmm play start")?,
        play_end_frame: reader.read_i32("pmm play end")?,
        audio_enabled: reader.read_u8("pmm audio enabled")? != 0,
        audio_path: reader.read_fixed_sjis(PATH_BYTES, "pmm audio path")?,
        avi_x_offset: reader.read_i32("pmm avi x")?,
        avi_y_offset: reader.read_i32("pmm avi y")?,
        avi_scale: reader.read_f32("pmm avi scale")?,
        avi_path: reader.read_fixed_sjis(PATH_BYTES, "pmm avi path")?,
        avi_status: reader.read_i32("pmm avi status")?,
        bg_img_x: reader.read_i32("pmm background x")?,
        bg_img_y: reader.read_i32("pmm background y")?,
        bg_img_scale: reader.read_f32("pmm background scale")?,
        bg_img_path: reader.read_fixed_sjis(PATH_BYTES, "pmm background path")?,
        bg_img_enabled: reader.read_u8("pmm background enabled")? != 0,
        show_info: reader.read_u8("pmm show info")? != 0,
        show_grid: reader.read_u8("pmm show grid")? != 0,
        show_ground_shadow: reader.read_u8("pmm ground shadow")? != 0,
        fps_limit: reader.read_f32("pmm fps limit")?,
        screen_capture_mode: reader.read_i32("pmm screen capture mode")?,
        post_draw_start_pos: reader.read_i32("pmm post draw start")?,
    })
}

fn read_camera_state(reader: &mut SafeReader<'_>) -> FormatResult<PmmCameraState> {
    Ok(PmmCameraState {
        position: reader.read_vec3("pmm camera position")?,
        target: reader.read_vec3("pmm camera target")?,
        rotation: reader.read_vec3("pmm camera rotation")?,
        orthographic: reader.read_u8("pmm camera ortho")? != 0,
    })
}

fn read_light_state(reader: &mut SafeReader<'_>) -> FormatResult<PmmLightState> {
    Ok(PmmLightState {
        color: reader.read_vec3("pmm light color")?,
        direction: reader.read_vec3("pmm light direction")?,
    })
}

fn read_initial_bones(reader: &mut SafeReader<'_>, count: usize) -> FormatResult<Vec<PmmBoneKey>> {
    let mut keys = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        keys.push(read_bone_key(reader, false)?);
    }
    Ok(keys)
}

fn read_initial_morphs(
    reader: &mut SafeReader<'_>,
    count: usize,
) -> FormatResult<Vec<PmmMorphKey>> {
    let mut keys = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        keys.push(read_morph_key(reader, false)?);
    }
    Ok(keys)
}

fn read_bone_key(reader: &mut SafeReader<'_>, additional: bool) -> FormatResult<PmmBoneKey> {
    let data_index = if additional {
        Some(reader.read_i32("pmm bone data index")?)
    } else {
        None
    };
    let (frame, prev_index, next_index) = read_key_header(reader, "pmm bone key")?;
    let interpolation = reader.read_array::<16>("pmm bone interpolation")?;
    let translation = reader.read_vec3("pmm bone translation")?;
    let rotation = reader.read_vec4("pmm bone rotation")?;
    let selected = reader.read_u8("pmm bone selected")? != 0;
    let physics_disabled = reader.read_u8("pmm bone physics")? != 0;
    Ok(PmmBoneKey {
        data_index,
        frame,
        prev_index,
        next_index,
        interpolation,
        translation,
        rotation,
        selected,
        physics_disabled,
    })
}

fn read_morph_key(reader: &mut SafeReader<'_>, additional: bool) -> FormatResult<PmmMorphKey> {
    let data_index = if additional {
        Some(reader.read_i32("pmm morph data index")?)
    } else {
        None
    };
    let (frame, prev_index, next_index) = read_key_header(reader, "pmm morph key")?;
    Ok(PmmMorphKey {
        data_index,
        frame,
        prev_index,
        next_index,
        weight: reader.read_f32("pmm morph weight")?,
        selected: reader.read_u8("pmm morph selected")? != 0,
    })
}

fn read_camera_key(reader: &mut SafeReader<'_>, additional: bool) -> FormatResult<PmmCameraKey> {
    let data_index = if additional {
        Some(reader.read_i32("pmm camera data index")?)
    } else {
        None
    };
    let (frame, prev_index, next_index) = read_key_header(reader, "pmm camera key")?;
    let distance = reader.read_f32("pmm camera distance")?;
    let position = reader.read_vec3("pmm camera position")?;
    let rotation = reader.read_vec3("pmm camera rotation")?;
    let follow_model_id = reader.read_i32("pmm camera follow model")?;
    let follow_bone_index = reader.read_i32("pmm camera follow bone")?;
    let interpolation = reader.read_array::<24>("pmm camera interpolation")?;
    let orthographic = reader.read_u8("pmm camera ortho")? != 0;
    let fov = reader.read_f32("pmm camera fov")?;
    let selected = reader.read_u8("pmm camera selected")? != 0;
    Ok(PmmCameraKey {
        data_index,
        frame,
        prev_index,
        next_index,
        distance,
        position,
        rotation,
        follow_model_id,
        follow_bone_index,
        interpolation,
        orthographic,
        fov,
        selected,
    })
}

fn read_light_key(reader: &mut SafeReader<'_>, additional: bool) -> FormatResult<PmmLightKey> {
    let data_index = if additional {
        Some(reader.read_i32("pmm light data index")?)
    } else {
        None
    };
    let (frame, prev_index, next_index) = read_key_header(reader, "pmm light key")?;
    Ok(PmmLightKey {
        data_index,
        frame,
        prev_index,
        next_index,
        color: reader.read_vec3("pmm light color")?,
        direction: reader.read_vec3("pmm light direction")?,
        selected: reader.read_u8("pmm light selected")? != 0,
    })
}

fn read_accessory_key(
    reader: &mut SafeReader<'_>,
    additional: bool,
) -> FormatResult<PmmAccessoryKey> {
    let data_index = if additional {
        Some(reader.read_i32("pmm accessory data index")?)
    } else {
        None
    };
    let (frame, prev_index, next_index) = read_key_header(reader, "pmm accessory key")?;
    Ok(PmmAccessoryKey {
        data_index,
        frame,
        prev_index,
        next_index,
        visibility_and_transparency: reader.read_u8("pmm accessory visibility")?,
        parent_model_id: reader.read_i32("pmm accessory parent model")?,
        parent_bone_index: reader.read_i32("pmm accessory parent bone")?,
        position: reader.read_vec3("pmm accessory position")?,
        rotation: reader.read_vec3("pmm accessory rotation")?,
        scale: reader.read_f32("pmm accessory scale")?,
        shadow: reader.read_u8("pmm accessory shadow")? != 0,
        selected: reader.read_u8("pmm accessory selected")? != 0,
    })
}

fn read_key_header(
    reader: &mut SafeReader<'_>,
    context: &'static str,
) -> FormatResult<(i32, i32, i32)> {
    let frame = read_nonneg_i32(reader, context)?;
    let prev_index = reader.read_i32(context)?;
    let next_index = reader.read_i32(context)?;
    Ok((frame, prev_index, next_index))
}

fn read_extra_keys<T>(
    reader: &mut SafeReader<'_>,
    limits: &Limits,
    what: &'static str,
    mut read_one: impl FnMut(&mut SafeReader<'_>) -> FormatResult<T>,
) -> FormatResult<Vec<T>> {
    let count = reader.read_count(limits.max_keyframes, what)?;
    let mut keys = Vec::with_capacity(reader.bounded_capacity(count));
    for _ in 0..count {
        keys.push(read_one(reader)?);
    }
    Ok(keys)
}

fn resolve_chain<T: Clone>(
    initial: T,
    first: i32,
    extra: &[T],
    next_of: impl Fn(&T) -> i32,
    context: &'static str,
) -> FormatResult<Vec<T>> {
    let mut chain = vec![initial];
    let mut cursor = first;
    let mut visited = vec![false; extra.len()];
    while cursor != 0 {
        if cursor < 0 {
            return Err(FormatError::Malformed(context));
        }
        let index = usize::try_from(cursor - 1).map_err(|_| FormatError::Malformed(context))?;
        if index >= extra.len() || visited[index] {
            return Err(FormatError::Malformed(context));
        }
        visited[index] = true;
        let key = &extra[index];
        chain.push(key.clone());
        cursor = next_of(key);
    }
    Ok(chain)
}

fn skip_display_keyframes(
    reader: &mut SafeReader<'_>,
    limits: &Limits,
    ik_count: usize,
    op_count: usize,
) -> FormatResult<()> {
    let initial_size = checked_size(14, ik_count, op_count, 8, "pmm display key")?;
    reader.skip(initial_size, "pmm display key")?;
    let count = reader.read_count(limits.max_keyframes, "pmm display keyframes")?;
    let extra_size = checked_size(18, ik_count, op_count, 8, "pmm display keyframes")?;
    skip_repeated(reader, count, extra_size, "pmm display keyframes")
}

fn skip_model_editor_state(
    reader: &mut SafeReader<'_>,
    bone_count: usize,
    morph_count: usize,
    ik_count: usize,
    op_count: usize,
) -> FormatResult<()> {
    skip_repeated(reader, bone_count, 31, "pmm bone states")?;
    skip_repeated(reader, morph_count, 4, "pmm morph states")?;
    reader.skip(ik_count, "pmm ik states")?;
    skip_repeated(reader, op_count, 16, "pmm op states")?;
    reader.skip(7, "pmm model footer")?;
    Ok(())
}

fn skip_repeated(
    reader: &mut SafeReader<'_>,
    count: usize,
    element_size: usize,
    what: &'static str,
) -> FormatResult<()> {
    let total = count
        .checked_mul(element_size)
        .ok_or(FormatError::SizeOverflow(what))?;
    reader.skip(total, what)
}

fn checked_size(
    base: usize,
    count: usize,
    repeated: usize,
    repeated_size: usize,
    what: &'static str,
) -> FormatResult<usize> {
    let repeated_total = repeated
        .checked_mul(repeated_size)
        .ok_or(FormatError::SizeOverflow(what))?;
    base.checked_add(count)
        .and_then(|size| size.checked_add(repeated_total))
        .ok_or(FormatError::SizeOverflow(what))
}

fn read_vstring(
    reader: &mut SafeReader<'_>,
    max_bytes: usize,
    what: &'static str,
) -> FormatResult<String> {
    let len = usize::from(reader.read_u8(what)?);
    if len > max_bytes {
        return Err(FormatError::CountLimitExceeded {
            what,
            count: len as u64,
            max: max_bytes,
        });
    }
    let bytes = reader.read_bytes(len, what)?;
    Ok(crate::encoding::decode_shift_jis(bytes))
}

fn read_nonneg_i32(reader: &mut SafeReader<'_>, what: &'static str) -> FormatResult<i32> {
    let value = reader.read_i32(what)?;
    if value < 0 {
        return Err(FormatError::InvalidValue {
            context: what,
            value: i64::from(value),
        });
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_i32(b: &mut Vec<u8>, value: i32) {
        b.extend_from_slice(&value.to_le_bytes());
    }

    fn push_f32(b: &mut Vec<u8>, value: f32) {
        b.extend_from_slice(&value.to_le_bytes());
    }

    fn push_fixed(b: &mut Vec<u8>, text: &str, len: usize) {
        let mut field = vec![0u8; len];
        let bytes = text.as_bytes();
        let count = bytes.len().min(len);
        field[..count].copy_from_slice(&bytes[..count]);
        b.extend_from_slice(&field);
    }

    fn push_vstr(b: &mut Vec<u8>, text: &str) {
        assert!(text.len() <= 255);
        b.push(text.len() as u8);
        b.extend_from_slice(text.as_bytes());
    }

    fn push_zeros(b: &mut Vec<u8>, len: usize) {
        b.resize(b.len() + len, 0);
    }

    fn push_header(b: &mut Vec<u8>, version: &str, model_count: u8) {
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(version.as_bytes());
        b.resize(HEADER_BYTES, 0);
        push_i32(b, 1920);
        push_i32(b, 1080);
        push_i32(b, 300);
        push_f32(b, 30.0);
        b.extend_from_slice(&[1, 0, 0, 0, 0, 1]);
        b.push(0);
        b.push(model_count);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_bone_key(
        b: &mut Vec<u8>,
        additional: bool,
        data_index: i32,
        frame: i32,
        prev: i32,
        next: i32,
        translation: [f32; 3],
        rotation: [f32; 4],
    ) {
        if additional {
            push_i32(b, data_index);
        }
        push_i32(b, frame);
        push_i32(b, prev);
        push_i32(b, next);
        push_zeros(b, 16);
        for value in translation {
            push_f32(b, value);
        }
        for value in rotation {
            push_f32(b, value);
        }
        b.push(0);
        b.push(0);
    }

    fn push_morph_key(
        b: &mut Vec<u8>,
        additional: bool,
        data_index: i32,
        frame: i32,
        prev: i32,
        next: i32,
        weight: f32,
    ) {
        if additional {
            push_i32(b, data_index);
        }
        push_i32(b, frame);
        push_i32(b, prev);
        push_i32(b, next);
        push_f32(b, weight);
        b.push(0);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_camera_key(
        b: &mut Vec<u8>,
        additional: bool,
        data_index: i32,
        frame: i32,
        prev: i32,
        next: i32,
        distance: f32,
        position: [f32; 3],
        rotation: [f32; 3],
    ) {
        if additional {
            push_i32(b, data_index);
        }
        push_i32(b, frame);
        push_i32(b, prev);
        push_i32(b, next);
        push_f32(b, distance);
        for value in position {
            push_f32(b, value);
        }
        for value in rotation {
            push_f32(b, value);
        }
        push_i32(b, 0);
        push_i32(b, -1);
        push_zeros(b, 24);
        b.push(0);
        push_f32(b, 45.0);
        b.push(1);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_light_key(
        b: &mut Vec<u8>,
        additional: bool,
        data_index: i32,
        frame: i32,
        prev: i32,
        next: i32,
        color: [f32; 3],
        direction: [f32; 3],
    ) {
        if additional {
            push_i32(b, data_index);
        }
        push_i32(b, frame);
        push_i32(b, prev);
        push_i32(b, next);
        for value in color {
            push_f32(b, value);
        }
        for value in direction {
            push_f32(b, value);
        }
        b.push(0);
    }

    fn push_accessory_key(
        b: &mut Vec<u8>,
        additional: bool,
        data_index: i32,
        frame: i32,
        prev: i32,
        next: i32,
    ) {
        if additional {
            push_i32(b, data_index);
        }
        push_i32(b, frame);
        push_i32(b, prev);
        push_i32(b, next);
        b.push(0x05);
        push_i32(b, 0);
        push_i32(b, -1);
        push_f32(b, 1.0);
        push_f32(b, 2.0);
        push_f32(b, 3.0);
        push_f32(b, 0.0);
        push_f32(b, 0.0);
        push_f32(b, 0.0);
        push_f32(b, 1.0);
        b.push(1);
        b.push(0);
    }

    fn push_editor_settings(b: &mut Vec<u8>) {
        push_i32(b, 42);
        push_i32(b, 0);
        push_i32(b, 10);
        push_i32(b, 1);
        b.push(2);
        b.push(1);
        b.push(0);
        push_i32(b, 0);
        push_i32(b, 100);
        b.push(0);
        push_fixed(b, "", PATH_BYTES);
        push_i32(b, 0);
        push_i32(b, 0);
        push_f32(b, 1.0);
        push_fixed(b, "", PATH_BYTES);
        push_i32(b, 0);
        push_i32(b, 0);
        push_i32(b, 0);
        push_f32(b, 1.0);
        push_fixed(b, "", PATH_BYTES);
        b.push(0);
        b.push(1);
        b.push(1);
        b.push(1);
        push_f32(b, 60.0);
        push_i32(b, 0);
        push_i32(b, 0);
    }

    fn v2_fixture() -> Vec<u8> {
        let mut b = Vec::new();
        push_header(&mut b, "0002", 1);

        b.push(0);
        push_vstr(&mut b, "Miku");
        push_vstr(&mut b, "Miku");
        push_fixed(&mut b, "Model/Miku.pmx", PATH_BYTES);
        b.push(0);

        push_i32(&mut b, 2);
        push_vstr(&mut b, "center");
        push_vstr(&mut b, "head");
        push_i32(&mut b, 1);
        push_vstr(&mut b, "blink");
        push_i32(&mut b, 1);
        push_i32(&mut b, 1);
        push_i32(&mut b, 1);
        push_i32(&mut b, 0);

        b.push(0);
        b.push(1);
        push_i32(&mut b, 1);
        for value in 0..4 {
            push_i32(&mut b, value);
        }
        b.push(2);
        b.extend_from_slice(&[1, 2]);
        push_i32(&mut b, -5);
        push_i32(&mut b, 100);

        push_bone_key(
            &mut b,
            false,
            0,
            0,
            0,
            1,
            [1.0, 2.0, 3.0],
            [0.0, 0.0, 0.0, 1.0],
        );
        push_bone_key(
            &mut b,
            false,
            0,
            0,
            0,
            0,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        );
        push_i32(&mut b, 1);
        push_bone_key(
            &mut b,
            true,
            5,
            10,
            0,
            0,
            [4.0, 5.0, 6.0],
            [0.0, 0.0, 0.0, 1.0],
        );

        push_morph_key(&mut b, false, 0, 0, 0, 1, 0.0);
        push_i32(&mut b, 1);
        push_morph_key(&mut b, true, 7, 5, 0, 0, 0.75);

        push_zeros(&mut b, 23);
        push_i32(&mut b, 1);
        push_zeros(&mut b, 27);

        push_zeros(&mut b, 2 * 31);
        push_zeros(&mut b, 4);
        push_zeros(&mut b, 1);
        push_zeros(&mut b, 16);
        push_zeros(&mut b, 7);

        push_camera_key(
            &mut b,
            false,
            0,
            0,
            0,
            1,
            40.0,
            [0.0, 10.0, -40.0],
            [0.0, 0.0, 0.0],
        );
        push_i32(&mut b, 1);
        push_camera_key(
            &mut b,
            true,
            9,
            30,
            0,
            0,
            35.0,
            [0.0, 12.0, -35.0],
            [10.0, 0.0, 0.0],
        );
        for value in [0.0, 10.0, -40.0] {
            push_f32(&mut b, value);
        }
        for value in [0.0, 10.0, 0.0] {
            push_f32(&mut b, value);
        }
        for value in [0.0, 0.0, 0.0] {
            push_f32(&mut b, value);
        }
        b.push(0);

        push_light_key(
            &mut b,
            false,
            0,
            0,
            0,
            0,
            [1.0, 1.0, 1.0],
            [-0.5, -0.5, 0.0],
        );
        push_i32(&mut b, 0);
        for value in [1.0, 1.0, 1.0] {
            push_f32(&mut b, value);
        }
        for value in [-0.3, -0.7, 0.0] {
            push_f32(&mut b, value);
        }

        b.push(0);
        push_i32(&mut b, 0);
        b.push(1);
        push_fixed(&mut b, "Clip", ACCESSORY_NAME_BYTES);
        b.push(0);
        push_fixed(&mut b, "Clip", ACCESSORY_NAME_BYTES);
        push_fixed(&mut b, "Accessory/clip.x", PATH_BYTES);
        b.push(1);
        push_accessory_key(&mut b, false, 0, 0, 0, 0);
        push_i32(&mut b, 0);
        push_zeros(&mut b, 39);

        push_editor_settings(&mut b);
        b
    }

    #[test]
    fn parses_v2_project_sections() {
        let bytes = v2_fixture();
        let project = parse(&bytes, &Limits::default()).unwrap();

        assert_eq!(project.version, PmmVersion::V2);
        assert_eq!(project.view_width, 1920);
        assert_eq!(project.view_height, 1080);
        assert_eq!(project.frame_width, 300);
        assert_eq!(project.ui_flags, [true, false, false, false, false, true]);
        assert_eq!(project.selected_model_id, 0);

        let model = &project.models[0];
        assert_eq!(model.id, 0);
        assert_eq!(model.name_jp, "Miku");
        assert_eq!(model.name_en, "Miku");
        assert_eq!(model.path, "Model/Miku.pmx");
        assert_eq!(model.selected_bone, 1);
        assert_eq!(model.selected_morphs, [0, 1, 2, 3]);
        assert_eq!(model.last_frame, 100);

        assert_eq!(model.bone_tracks.len(), 2);
        assert_eq!(model.bone_tracks[0].bone_name, "center");
        assert_eq!(model.bone_tracks[0].keys.len(), 2);
        assert_eq!(model.bone_tracks[0].keys[1].frame, 10);
        assert_eq!(model.bone_tracks[0].keys[1].data_index, Some(5));
        assert_eq!(model.bone_tracks[0].keys[1].translation, [4.0, 5.0, 6.0]);
        assert_eq!(model.bone_tracks[1].keys.len(), 1);

        assert_eq!(model.morph_tracks.len(), 1);
        assert_eq!(model.morph_tracks[0].morph_name, "blink");
        assert_eq!(model.morph_tracks[0].keys.len(), 2);
        assert_eq!(model.morph_tracks[0].keys[1].weight, 0.75);

        let camera = project.camera.as_ref().unwrap();
        assert_eq!(camera.initial.distance, 40.0);
        assert_eq!(camera.keys.len(), 2);
        assert_eq!(camera.keys[1].frame, 30);
        let camera_state = project.camera_state.unwrap();
        assert_eq!(camera_state.position, [0.0, 10.0, -40.0]);
        assert_eq!(camera_state.target, [0.0, 10.0, 0.0]);

        let light = project.light.as_ref().unwrap();
        assert_eq!(light.initial.color, [1.0, 1.0, 1.0]);
        assert_eq!(light.keys.len(), 1);
        assert_eq!(light.keys[0].frame, 0);
        assert_eq!(light.keys[0].direction, [-0.5, -0.5, 0.0]);
        let light_state = project.light_state.unwrap();
        assert_eq!(light_state.direction, [-0.3, -0.7, 0.0]);

        assert_eq!(project.accessories.len(), 1);
        let accessory = &project.accessories[0];
        assert_eq!(accessory.name, "Clip");
        assert_eq!(accessory.path, "Accessory/clip.x");
        assert_eq!(accessory.track.initial.parent_bone_index, -1);
        assert!(accessory.track.initial.shadow);

        let editor = project.editor.as_ref().unwrap();
        assert_eq!(editor.current_frame, 42);
        assert_eq!(project.fps(), Some(60.0));
        assert_eq!(project.trailing_offset, bytes.len());
    }

    #[test]
    fn parses_v1_name_table() {
        let mut bytes = Vec::new();
        push_header(&mut bytes, "0001", 2);
        push_fixed(&mut bytes, "Miku", NAME_BYTES);
        push_fixed(&mut bytes, "Rin", NAME_BYTES);

        let project = parse(&bytes, &Limits::default()).unwrap();
        assert_eq!(project.version, PmmVersion::V1);
        assert_eq!(project.models.len(), 2);
        assert_eq!(project.models[0].name_jp, "Miku");
        assert_eq!(project.models[1].name_jp, "Rin");
        assert!(project.models[0].bone_tracks.is_empty());
        assert_eq!(project.trailing_offset, bytes.len());
    }

    #[test]
    fn malformed_corpus_never_panics() {
        crate::malformed::hammer("pmm", &v2_fixture(), &|bytes| {
            let _ = parse(bytes, &Limits::default());
        });
    }

    #[test]
    fn rejects_unknown_version_and_bad_header() {
        let mut bytes = vec![0u8; HEADER_BYTES];
        assert_eq!(
            parse(&bytes, &Limits::default()),
            Err(FormatError::InvalidHeader)
        );

        bytes[..MAGIC.len()].copy_from_slice(MAGIC);
        bytes[MAGIC.len()..MAGIC.len() + 4].copy_from_slice(b"0003");
        assert_eq!(
            parse(&bytes, &Limits::default()),
            Err(FormatError::Unsupported("pmm version"))
        );
    }

    #[test]
    fn enforces_model_limit() {
        let bytes = v2_fixture();
        let limits = Limits {
            max_models: 0,
            ..Limits::default()
        };
        assert!(matches!(
            parse(&bytes, &limits),
            Err(FormatError::CountLimitExceeded { .. })
        ));
    }

    #[test]
    fn truncated_projects_never_panic() {
        let bytes = v2_fixture();
        let limits = Limits::default();
        for cut in 0..bytes.len() {
            assert!(
                parse(&bytes[..cut], &limits).is_err(),
                "truncation at {cut} should fail"
            );
        }
        assert!(parse(&bytes, &limits).is_ok());
    }

    #[test]
    fn resolve_chain_rejects_cycles_and_invalid_indexes() {
        assert_eq!(
            resolve_chain(0, 0, &[], |value| *value, "test").unwrap(),
            [0]
        );

        let cyclic = [1i32];
        assert_eq!(
            resolve_chain(0, 1, &cyclic, |value| *value, "test"),
            Err(FormatError::Malformed("test"))
        );

        let out_of_range = [0i32];
        assert_eq!(
            resolve_chain(0, 2, &out_of_range, |value| *value, "test"),
            Err(FormatError::Malformed("test"))
        );
        assert_eq!(
            resolve_chain(0, -1, &out_of_range, |value| *value, "test"),
            Err(FormatError::Malformed("test"))
        );
    }
}
