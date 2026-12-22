use std::path::PathBuf;

use glam::Vec3;
use mmn_render::{MaterialOverride, MaterialSidecar, MmdRenderer, RenderScene, SceneSettings};

pub const SHADER_PACKS: &[&str] = &[
    "toon",
    "raycast",
    "pdaft-ft",
    "pdmm-toon",
    "pjsk-sekai",
    "pdx-f2nd",
];

pub const MATERIAL_PRESETS: &[&str] = &[
    "auto", "skin", "hair", "cloth", "tights", "metal", "eyelash", "emissive", "hidden",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookDevTab {
    Scene,
    Lighting,
    Materials,
}

pub struct LookDevPanel {
    pub open: bool,
    pub tab: LookDevTab,
    pub selected_material: usize,
    pub selected_preset: usize,
    pub status: String,
    pub scene_path: PathBuf,
    pub mmnmat_path: PathBuf,
    pub pending_shader: Option<String>,
    pub pending_toggle_play: bool,
    pub pending_toggle_physics: bool,
    pub pending_toggle_camera: bool,
    pub mat_dirty: bool,
}

impl LookDevPanel {
    pub fn new(scene_path: PathBuf, mmnmat_path: PathBuf) -> Self {
        Self {
            open: false,
            tab: LookDevTab::Scene,
            selected_material: 0,
            selected_preset: 0,
            status: "Press F2 to toggle Look-Dev".to_string(),
            scene_path,
            mmnmat_path,
            pending_shader: None,
            pending_toggle_play: false,
            pending_toggle_physics: false,
            pending_toggle_camera: false,
            mat_dirty: false,
        }
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        current_shader: &mut String,
        renderer: &mut MmdRenderer,
        scene: &mut RenderScene,
    ) {
        if !self.open {
            return;
        }

        let top_frame = egui::Frame::side_top_panel(&ctx.style())
            .fill(egui::Color32::from_rgba_unmultiplied(14, 16, 22, 224))
            .inner_margin(egui::Margin::symmetric(12, 6));

        egui::TopBottomPanel::top("mmn_transport_bar")
            .frame(top_frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("MikuMikuNEXT").strong());
                    ui.separator();
                    if ui.small_button("Play/Pause").clicked() {
                        self.pending_toggle_play = true;
                    }
                    if ui.small_button("Physics").clicked() {
                        self.pending_toggle_physics = true;
                    }
                    if ui.small_button("Camera").clicked() {
                        self.pending_toggle_camera = true;
                    }
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!("Shader: {current_shader}"))
                            .color(egui::Color32::from_rgb(130, 195, 255)),
                    );
                });
            });

        let panel_frame = egui::Frame::side_top_panel(&ctx.style())
            .fill(egui::Color32::from_rgba_unmultiplied(16, 18, 24, 232))
            .inner_margin(egui::Margin::same(12));

        egui::SidePanel::right("mmn_lookdev_panel")
            .frame(panel_frame)
            .default_width(276.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.heading("Look-Dev Studio");
                    ui.label(
                        egui::RichText::new("F2 toggle  •  Live PBR / Shader controls")
                            .small()
                            .color(egui::Color32::from_rgb(155, 165, 185)),
                    );
                    ui.separator();

                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.tab, LookDevTab::Scene, "Scene");
                        ui.selectable_value(&mut self.tab, LookDevTab::Lighting, "Lighting");
                        ui.selectable_value(&mut self.tab, LookDevTab::Materials, "Materials");
                    });
                    ui.separator();

                    // === SCENE SECTION ===
                    if self.tab == LookDevTab::Scene {
                        ui.label(egui::RichText::new("SCENE").strong());
                        egui::ComboBox::from_label("Shader Pack")
                            .selected_text(current_shader.as_str())
                            .show_ui(ui, |ui| {
                                for &pack in SHADER_PACKS {
                                    if ui
                                        .selectable_label(current_shader.as_str() == pack, pack)
                                        .clicked()
                                    {
                                        *current_shader = pack.to_string();
                                        self.pending_shader = Some(pack.to_string());
                                    }
                                }
                            });
                    }

                    if self.tab == LookDevTab::Lighting {
                        ui.label(egui::RichText::new("LIGHTING & RAYCAST").strong());
                    }

                    let mut lx = renderer.light_dir.x;
                    let mut ly = renderer.light_dir.y;
                    let mut lz = renderer.light_dir.z;
                    let mut light_changed = false;
                    light_changed |= ui
                        .add(egui::Slider::new(&mut lx, -1.0..=1.0).text("Light X"))
                        .changed();
                    light_changed |= ui
                        .add(egui::Slider::new(&mut ly, -1.0..=1.0).text("Light Y"))
                        .changed();
                    light_changed |= ui
                        .add(egui::Slider::new(&mut lz, -1.0..=1.0).text("Light Z"))
                        .changed();
                    if light_changed {
                        let v = Vec3::new(lx, ly, lz);
                        if v.length_squared() > 1e-6 {
                            renderer.light_dir = v.normalize();
                        }
                    }

                    ui.add(
                        egui::Slider::new(
                            &mut renderer.controller_uniforms.shadow_strength,
                            0.0..=1.5,
                        )
                        .text("Shadow"),
                    );
                    ui.add(
                        egui::Slider::new(&mut renderer.bloom_intensity, 0.0..=1.5).text("Bloom"),
                    );
                    ui.add(
                        egui::Slider::new(&mut renderer.controller_uniforms.exposure, 0.3..=2.5)
                            .text("Exposure"),
                    );
                    ui.checkbox(&mut renderer.fxaa_enabled, "FXAA Anti-Aliasing");

                    if ui.button("Save .mmnscene").clicked() {
                        let cfg = SceneSettings {
                            shader: Some(current_shader.clone()),
                            light_dir: Some(renderer.light_dir.to_array()),
                            shadow_strength: Some(renderer.controller_uniforms.shadow_strength),
                            bloom_threshold: Some(renderer.bloom_threshold),
                            bloom_intensity: Some(renderer.bloom_intensity),
                            fxaa: Some(renderer.fxaa_enabled),
                            exposure: Some(renderer.controller_uniforms.exposure),
                            vignette: Some(renderer.vignette),
                        };
                        self.status = match cfg.save_to_path(&self.scene_path) {
                            Ok(()) => format!("Saved {}", self.scene_path.display()),
                            Err(e) => format!("Save failed: {e}"),
                        };
                    }

                    ui.separator();

                    // === MATERIAL SECTION ===
                    ui.label(egui::RichText::new("MATERIAL").strong());
                    if scene.materials.is_empty() {
                        ui.label("No model materials loaded.");
                    } else {
                        if self.selected_material >= scene.materials.len() {
                            self.selected_material = 0;
                        }
                        let cur_name = scene.materials[self.selected_material].name.clone();
                        egui::ComboBox::from_label("Target")
                            .selected_text(cur_name)
                            .show_ui(ui, |ui| {
                                for (i, m) in scene.materials.iter().enumerate() {
                                    if ui
                                        .selectable_label(self.selected_material == i, &m.name)
                                        .clicked()
                                    {
                                        self.selected_material = i;
                                    }
                                }
                            });

                        let mat_name = {
                            let mat = &mut scene.materials[self.selected_material];
                            let mut visible = mat.diffuse[3] > 0.01;
                            if ui.checkbox(&mut visible, "Visible").changed() {
                                mat.diffuse[3] = if visible { 1.0 } else { 0.0 };
                                mat.draw_edge = visible;
                                self.mat_dirty = true;
                            }
                            mat.name.clone()
                        };

                        egui::ComboBox::from_label("Preset")
                            .selected_text(MATERIAL_PRESETS[self.selected_preset])
                            .show_ui(ui, |ui| {
                                for (pi, &preset) in MATERIAL_PRESETS.iter().enumerate() {
                                    if ui
                                        .selectable_label(self.selected_preset == pi, preset)
                                        .clicked()
                                    {
                                        self.selected_preset = pi;
                                        if preset != "auto" {
                                            let mut ov_sc = MaterialSidecar::default();
                                            ov_sc.materials.insert(
                                                mat_name.clone(),
                                                MaterialOverride {
                                                    preset: Some(preset.to_string()),
                                                    ..Default::default()
                                                },
                                            );
                                            scene.apply_mmnmat(&ov_sc);
                                            self.mat_dirty = true;
                                        }
                                    }
                                }
                            });

                        let mat = &mut scene.materials[self.selected_material];
                        let mut rough = if mat.roughness_override >= 0.0 {
                            mat.roughness_override
                        } else {
                            (1.0 / (mat.specularity.max(1.0).sqrt() + 1.0)).clamp(0.04, 1.0)
                        };
                        if ui
                            .add(egui::Slider::new(&mut rough, 0.04..=1.0).text("Roughness"))
                            .changed()
                        {
                            mat.roughness_override = rough;
                            self.mat_dirty = true;
                        }

                        let mut metal = if mat.metallic_override >= 0.0 {
                            mat.metallic_override
                        } else {
                            0.0
                        };
                        if ui
                            .add(egui::Slider::new(&mut metal, 0.0..=1.0).text("Metallic"))
                            .changed()
                        {
                            mat.metallic_override = metal;
                            self.mat_dirty = true;
                        }

                        if ui
                            .add(
                                egui::Slider::new(&mut mat.normal_strength, 0.0..=4.0)
                                    .text("Normal Strength"),
                            )
                            .changed()
                        {
                            self.mat_dirty = true;
                        }

                        if ui
                            .add(
                                egui::Slider::new(&mut mat.emissive_intensity, 0.0..=4.0)
                                    .text("Emissive"),
                            )
                            .changed()
                        {
                            self.mat_dirty = true;
                        }

                        if ui.button("Save .mmnmat").clicked() {
                            let mat = &scene.materials[self.selected_material];
                            let mut sidecar = if self.mmnmat_path.is_file() {
                                MaterialSidecar::load_from_path(&self.mmnmat_path)
                                    .unwrap_or_default()
                            } else {
                                MaterialSidecar::default()
                            };
                            let entry = sidecar.materials.entry(mat.name.clone()).or_default();
                            entry.visible = Some(mat.diffuse[3] > 0.01);
                            entry.roughness =
                                (mat.roughness_override >= 0.0).then_some(mat.roughness_override);
                            entry.metalness =
                                (mat.metallic_override >= 0.0).then_some(mat.metallic_override);
                            entry.normal_strength = Some(mat.normal_strength);
                            entry.emissive_intensity = Some(mat.emissive_intensity);
                            if self.selected_preset > 0 {
                                entry.preset =
                                    Some(MATERIAL_PRESETS[self.selected_preset].to_string());
                            }
                            self.status = match sidecar.save_to_path(&self.mmnmat_path) {
                                Ok(()) => format!("Saved {}", self.mmnmat_path.display()),
                                Err(e) => format!("Save failed: {e}"),
                            };
                        }
                    }

                    ui.separator();
                    ui.label(
                        egui::RichText::new(&self.status)
                            .small()
                            .color(egui::Color32::from_rgb(180, 210, 235)),
                    );
                });
            });
    }
}
