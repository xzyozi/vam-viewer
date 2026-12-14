use eframe::egui;
use glam::Vec3;
use std::path::{Path, PathBuf};
use tracing::{info, warn};

use crate::cache::{BaseFigureCacheConfig, MeshData};
use crate::exporter::export_obj;
use crate::renderer::camera::OrbitCamera;
use crate::renderer::{RenderParams, ViewportRenderer};
use crate::vam::morph::{MorphAsset, apply_morphs, build_demo_morphs};
use crate::vam::var::VarPackageIndex;

/// `vam-viewer` メインアプリケーション状態。
pub struct VamViewerApp {
    cache_config: BaseFigureCacheConfig,
    vam_path_input: String,
    var_packages: Vec<VarPackageIndex>,
    selected_var_idx: Option<usize>,
    base_mesh: MeshData,
    deformed_mesh: MeshData,
    morphs: Vec<(MorphAsset, f32)>,
    morph_search: String,
    category_filter: String,
    camera: OrbitCamera,
    light_yaw: f32,
    light_pitch: f32,
    light_intensity: f32,
    ambient: f32,
    base_color: [f32; 3],
    status_message: String,
    dirty_mesh: bool,
    dirty_render: bool,
    renderer: Option<ViewportRenderer>,
}

impl VamViewerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let base_mesh = MeshData::sample_head_proxy();
        let deformed_mesh = base_mesh.clone();
        let morphs = build_demo_morphs(&base_mesh.vertices);

        let renderer = cc
            .wgpu_render_state
            .as_ref()
            .map(|rs| ViewportRenderer::new(rs, &deformed_mesh));

        if renderer.is_none() {
            warn!("wgpu RenderState が利用できないため 3D 描画をスキップします");
        }

        let cache_dir = std::env::temp_dir().join("vam-viewer-cache");
        Self {
            cache_config: BaseFigureCacheConfig::new(cache_dir),
            vam_path_input: String::new(),
            var_packages: Vec::new(),
            selected_var_idx: None,
            base_mesh,
            deformed_mesh,
            morphs,
            morph_search: String::new(),
            category_filter: "All".to_string(),
            camera: OrbitCamera::default(),
            light_yaw: 0.6,
            light_pitch: 0.8,
            light_intensity: 0.85,
            ambient: 0.22,
            base_color: [0.85, 0.72, 0.66],
            status_message:
                "プロキシメッシュ読込完了（VaMフォルダを指定すると .var をスキャンできます）"
                    .to_string(),
            dirty_mesh: false,
            dirty_render: true,
            renderer,
        }
    }

    fn scan_vam_directory(&mut self) {
        let path = PathBuf::from(self.vam_path_input.trim());
        match BaseFigureCacheConfig::validate_vam_root(&path) {
            Ok(()) => {
                self.cache_config.vam_root = Some(path.clone());
                self.var_packages.clear();
                self.selected_var_idx = None;
                let addon_dir = path.join("AddonPackages");
                if addon_dir.is_dir() {
                    collect_var_files(&addon_dir, &mut self.var_packages);
                }
                self.status_message = format!(
                    "VaM環境を認識しました: {} (.var {} 件)",
                    path.display(),
                    self.var_packages.len()
                );
                info!("{}", self.status_message);
            }
            Err(e) => {
                self.status_message = format!("VaM環境検証エラー: {e}");
                warn!("{}", self.status_message);
            }
        }
    }

    fn rebuild_deformed_mesh(&mut self) {
        let active: Vec<(&[crate::vam::morph::MorphDelta], f32)> = self
            .morphs
            .iter()
            .filter(|(_, w)| w.abs() >= 1e-6)
            .map(|(m, w)| (m.deltas.as_slice(), *w))
            .collect();
        self.deformed_mesh.vertices = apply_morphs(&self.base_mesh.vertices, &active);
        self.dirty_mesh = false;
        self.dirty_render = true;
    }

    fn light_direction(&self) -> Vec3 {
        let cp = self.light_pitch.cos();
        Vec3::new(
            cp * self.light_yaw.sin(),
            self.light_pitch.sin(),
            cp * self.light_yaw.cos(),
        )
        .normalize()
    }
}

fn collect_var_files(dir: &Path, out: &mut Vec<VarPackageIndex>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_var_files(&p, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("var"))
            && let Ok(pkg) = VarPackageIndex::open(&p)
        {
            out.push(pkg);
        }
    }
}

impl eframe::App for VamViewerApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        egui::Panel::top("top_status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("vam-viewer");
                ui.separator();
                ui.label(format!("頂点数: {}", self.deformed_mesh.vertices.len()));
                ui.separator();
                ui.label(&self.status_message);
            });
        });

        egui::Panel::left("asset_morph_panel")
            .default_size(320.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.collapsing("VaM ローカル環境", |ui| {
                        ui.label("VaM ルートフォルダ:");
                        ui.text_edit_singleline(&mut self.vam_path_input);
                        if ui.button("ディレクトリ検証 & .var スキャン").clicked() {
                            self.scan_vam_directory();
                        }
                    });

                    ui.separator();
                    ui.collapsing(
                        format!(".var パッケージ ({})", self.var_packages.len()),
                        |ui| {
                            for (idx, pkg) in self.var_packages.iter().enumerate() {
                                let label = if pkg.meta.package_name.is_empty() {
                                    pkg.path
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("unknown.var")
                                        .to_string()
                                } else {
                                    format!("{}.{}", pkg.meta.creator_name, pkg.meta.package_name)
                                };
                                if ui
                                    .selectable_label(self.selected_var_idx == Some(idx), label)
                                    .clicked()
                                {
                                    self.selected_var_idx = Some(idx);
                                }
                            }
                            if let Some(idx) = self.selected_var_idx
                                && let Some(pkg) = self.var_packages.get(idx)
                            {
                                ui.separator();
                                ui.label(format!("エントリ数: {}", pkg.entries.len()));
                                for entry in pkg.entries.iter().take(15) {
                                    ui.small(entry);
                                }
                            }
                        },
                    );

                    ui.separator();
                    ui.heading("モーフ管理");
                    ui.horizontal(|ui| {
                        ui.label("検索:");
                        ui.text_edit_singleline(&mut self.morph_search);
                    });
                    ui.horizontal(|ui| {
                        ui.label("カテゴリ:");
                        egui::ComboBox::from_id_salt("morph_category_filter")
                            .selected_text(&self.category_filter)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.category_filter,
                                    "All".to_string(),
                                    "All",
                                );
                                ui.selectable_value(
                                    &mut self.category_filter,
                                    "Demo".to_string(),
                                    "Demo",
                                );
                            });
                    });

                    let query = self.morph_search.to_ascii_lowercase();
                    let mut reset_clicked = false;
                    for (morph, weight) in &mut self.morphs {
                        if self.category_filter != "All" && morph.meta.group != self.category_filter
                        {
                            continue;
                        }
                        if !query.is_empty()
                            && !morph
                                .meta
                                .display_name
                                .to_ascii_lowercase()
                                .contains(&query)
                        {
                            continue;
                        }
                        let slider = egui::Slider::new(weight, morph.meta.min..=morph.meta.max)
                            .text(&morph.meta.display_name);
                        if ui.add(slider).changed() {
                            self.dirty_mesh = true;
                        }
                    }
                    if ui.button("モーフをすべてリセット").clicked() {
                        reset_clicked = true;
                    }
                    if reset_clicked {
                        for (_, weight) in &mut self.morphs {
                            *weight = 0.0;
                        }
                        self.dirty_mesh = true;
                    }

                    ui.separator();
                    ui.collapsing("ライティング / マテリアル", |ui| {
                        if ui
                            .add(
                                egui::Slider::new(
                                    &mut self.light_yaw,
                                    -std::f32::consts::PI..=std::f32::consts::PI,
                                )
                                .text("Light Yaw"),
                            )
                            .changed()
                        {
                            self.dirty_render = true;
                        }
                        if ui
                            .add(
                                egui::Slider::new(&mut self.light_pitch, -1.4..=1.4)
                                    .text("Light Pitch"),
                            )
                            .changed()
                        {
                            self.dirty_render = true;
                        }
                        if ui
                            .add(
                                egui::Slider::new(&mut self.light_intensity, 0.0..=2.0)
                                    .text("Intensity"),
                            )
                            .changed()
                        {
                            self.dirty_render = true;
                        }
                        if ui
                            .add(egui::Slider::new(&mut self.ambient, 0.0..=1.0).text("Ambient"))
                            .changed()
                        {
                            self.dirty_render = true;
                        }
                        if ui.color_edit_button_rgb(&mut self.base_color).changed() {
                            self.dirty_render = true;
                        }
                    });

                    ui.separator();
                    if ui.button("現在のメッシュを .obj へ書き出し").clicked() {
                        let out_path = std::env::temp_dir().join("vam_viewer_export.obj");
                        match export_obj(&self.deformed_mesh, &out_path) {
                            Ok(()) => {
                                self.status_message =
                                    format!("OBJ を書き出しました: {}", out_path.display());
                            }
                            Err(e) => {
                                self.status_message = format!("OBJ 書き出しエラー: {e}");
                            }
                        }
                    }
                });
            });

        egui::CentralPanel::default().show(ui, |ui| {
            let avail = ui.available_size();
            let px_per_point = ui.ctx().pixels_per_point();
            let target_w = ((avail.x * px_per_point).round() as u32).max(16);
            let target_h = ((avail.y * px_per_point).round() as u32).max(16);

            if self.dirty_mesh {
                self.rebuild_deformed_mesh();
            }

            let light_dir = self.light_direction();
            if let (Some(render_state), Some(renderer)) =
                (frame.wgpu_render_state(), self.renderer.as_mut())
            {
                let prev_size = renderer.size();
                renderer.ensure_size(render_state, target_w, target_h);
                if renderer.size() != prev_size {
                    self.dirty_render = true;
                }
                if self.dirty_render {
                    renderer.update_mesh(
                        &render_state.device,
                        &render_state.queue,
                        &self.deformed_mesh.vertices,
                        &self.deformed_mesh.indices,
                    );
                    renderer.render(
                        &render_state.device,
                        &render_state.queue,
                        &self.camera,
                        &RenderParams {
                            light_dir,
                            light_intensity: self.light_intensity,
                            base_color: self.base_color,
                            ambient: self.ambient,
                        },
                    );
                    self.dirty_render = false;
                }

                let response = ui.add(
                    egui::Image::new((renderer.texture_id(), avail))
                        .sense(egui::Sense::click_and_drag()),
                );

                if response.dragged_by(egui::PointerButton::Primary) {
                    let d = response.drag_delta();
                    self.camera.orbit(d.x, d.y);
                    self.dirty_render = true;
                }
                if response.dragged_by(egui::PointerButton::Secondary)
                    || response.dragged_by(egui::PointerButton::Middle)
                {
                    let d = response.drag_delta();
                    self.camera.pan(d.x, d.y);
                    self.dirty_render = true;
                }
                if response.hovered() {
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if scroll.abs() > 0.01 {
                        self.camera.zoom(scroll);
                        self.dirty_render = true;
                    }
                }
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label("wgpu 3D ビューポートが利用できません");
                });
            }
        });
    }
}
