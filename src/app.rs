use eframe::egui;
use glam::Vec3;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{info, warn};
use zip::ZipArchive;

use crate::cache::{BaseFigureCacheConfig, MeshData};
use crate::error::Result;
use crate::exporter::export_obj;
use crate::renderer::camera::OrbitCamera;
use crate::renderer::{RenderParams, ViewportRenderer};
use crate::vam::morph::{MorphAsset, apply_morphs, build_demo_morphs, parse_vmb, parse_vmi};
use crate::vam::preset::{ParsedScene, parse_preset_json, parse_scene_json};
use crate::vam::vab::parse_vab;
use crate::vam::var::VarPackageIndex;

/// 開いているアーカイブ（`.var` または複数の `.var` を含む `.zip`）のインデックス。
#[derive(Debug, Clone)]
struct LoadedArchive {
    path: PathBuf,
    vab_entries: Vec<String>,
    vmi_entries: Vec<String>,
    preset_entries: Vec<String>,
    scene_entries: Vec<String>,
    nested_vars: Vec<String>,
}

/// 選択中または直近解析したシーン/プリセット概要。
#[derive(Debug, Clone, Default)]
struct ActivePresetSummary {
    label: String,
    morph_count: usize,
    clothing_count: usize,
    hair_count: usize,
    texture_count: usize,
    scene: Option<ParsedScene>,
}

/// `vam-viewer` メインアプリケーション状態。
pub struct VamViewerApp {
    cache_config: BaseFigureCacheConfig,
    vam_path_input: String,
    var_packages: Vec<VarPackageIndex>,
    selected_var_idx: Option<usize>,
    loaded_archive: Option<LoadedArchive>,
    selected_nested_var: Option<String>,
    nested_var_index: Option<VarPackageIndex>,
    nested_var_bytes: Vec<u8>,
    asset_search: String,
    preset_summary: Option<ActivePresetSummary>,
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
    double_sided: bool,
    status_message: String,
    dirty_mesh: bool,
    dirty_render: bool,
    renderer: Option<ViewportRenderer>,
}

impl VamViewerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_japanese_fonts(&cc.egui_ctx);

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
            loaded_archive: None,
            selected_nested_var: None,
            nested_var_index: None,
            nested_var_bytes: Vec::new(),
            asset_search: String::new(),
            preset_summary: None,
            base_mesh,
            deformed_mesh,
            morphs,
            morph_search: String::new(),
            category_filter: "All".to_string(),
            camera: OrbitCamera::default(),
            light_yaw: 0.6,
            light_pitch: 0.8,
            light_intensity: 0.85,
            ambient: 0.28,
            base_color: [0.85, 0.72, 0.66],
            double_sided: true,
            status_message:
                "プロキシメッシュ表示中（.var / .zip / .vab を開くかドロップしてプレビューできます）"
                    .to_string(),
            dirty_mesh: false,
            dirty_render: true,
            renderer,
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();

        match ext.as_str() {
            "vab" => match std::fs::read(&path).map_err(Into::into).and_then(|b| {
                let fallback = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("mesh")
                    .to_string();
                parse_vab(&b, &fallback)
            }) {
                Ok(mesh) => {
                    self.set_active_mesh(mesh, Vec::new());
                    self.status_message = format!("単体 .vab を読込: {}", path.display());
                }
                Err(e) => {
                    self.status_message = format!(".vab 読込エラー: {e}");
                }
            },
            "var" | "zip" => match index_archive(&path) {
                Ok(archive) => {
                    self.status_message = format!(
                        "アーカイブ読込: {} (.vab {} 件, .vmi {} 件, ネスト.var {} 件)",
                        path.file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("archive"),
                        archive.vab_entries.len(),
                        archive.vmi_entries.len(),
                        archive.nested_vars.len()
                    );
                    info!("{}", self.status_message);
                    self.loaded_archive = Some(archive);
                    self.selected_nested_var = None;
                    self.nested_var_index = None;
                    self.nested_var_bytes.clear();
                }
                Err(e) => {
                    self.status_message = format!("アーカイブ読込エラー: {e}");
                    warn!("{}", self.status_message);
                }
            },
            _ => {
                self.status_message = format!("未対応の拡張子です: {}", path.display());
            }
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

    fn select_nested_var(&mut self, var_entry_name: &str) {
        let Some(archive) = &self.loaded_archive else {
            return;
        };
        match read_zip_entry(&archive.path, var_entry_name) {
            Ok(bytes) => match VarPackageIndex::open_reader(
                PathBuf::from(var_entry_name),
                Cursor::new(bytes.as_slice()),
            ) {
                Ok(idx) => {
                    self.selected_nested_var = Some(var_entry_name.to_string());
                    self.nested_var_bytes = bytes;
                    self.status_message = format!(
                        "ネスト .var 選択: {}.{} (エントリ {} 件)",
                        idx.meta.creator_name,
                        idx.meta.package_name,
                        idx.entries.len()
                    );
                    self.nested_var_index = Some(idx);
                }
                Err(e) => {
                    self.status_message = format!("ネスト .var 解析エラー: {e}");
                }
            },
            Err(e) => {
                self.status_message = format!("ネスト .var 読込エラー: {e}");
            }
        }
    }

    fn load_vab_from_archive(&mut self, entry_name: &str, from_nested: bool) {
        let bytes_res = if from_nested {
            VarPackageIndex::read_entry_from_reader(
                Cursor::new(self.nested_var_bytes.as_slice()),
                entry_name,
            )
        } else if let Some(archive) = &self.loaded_archive {
            read_zip_entry(&archive.path, entry_name)
        } else {
            return;
        };

        let fallback = Path::new(entry_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("vab_mesh");

        match bytes_res.and_then(|b| parse_vab(&b, fallback)) {
            Ok(mesh) => {
                let vert_count = mesh.vertices.len();
                let tri_count = mesh.indices.len() / 3;
                self.set_active_mesh(mesh, Vec::new());
                self.status_message =
                    format!("メッシュ表示中: {entry_name} (頂点 {vert_count}, 三角形 {tri_count})");
            }
            Err(e) => {
                self.status_message = format!(".vab パース失敗 ({entry_name}): {e}");
            }
        }
    }

    fn load_preset_or_scene(&mut self, entry_name: &str, from_nested: bool) {
        let bytes_res = if from_nested {
            VarPackageIndex::read_entry_from_reader(
                Cursor::new(self.nested_var_bytes.as_slice()),
                entry_name,
            )
        } else if let Some(archive) = &self.loaded_archive {
            read_zip_entry(&archive.path, entry_name)
        } else {
            return;
        };

        let Ok(bytes) = bytes_res else {
            self.status_message = format!("プリセット読込失敗: {entry_name}");
            return;
        };
        let text = String::from_utf8_lossy(&bytes);
        if entry_name.to_ascii_lowercase().contains("saves/scene/") {
            match parse_scene_json(&text) {
                Ok(scene) => {
                    let morph_count: usize =
                        scene.persons.iter().map(|p| p.preset.morphs.len()).sum();
                    let clothing_count: usize =
                        scene.persons.iter().map(|p| p.preset.clothing.len()).sum();
                    let hair_count: usize = scene.persons.iter().map(|p| p.preset.hair.len()).sum();
                    let texture_count: usize =
                        scene.persons.iter().map(|p| p.preset.textures.len()).sum();
                    self.status_message = format!(
                        "シーン解析: {entry_name} (Person {} 名, モーフ {} 件)",
                        scene.persons.len(),
                        morph_count
                    );
                    self.preset_summary = Some(ActivePresetSummary {
                        label: entry_name.to_string(),
                        morph_count,
                        clothing_count,
                        hair_count,
                        texture_count,
                        scene: Some(scene),
                    });
                }
                Err(e) => self.status_message = format!("シーン解析エラー: {e}"),
            }
        } else {
            match parse_preset_json(&text) {
                Ok(preset) => {
                    self.status_message = format!(
                        "プリセット解析: {entry_name} (モーフ {}, 衣装 {}, 髪 {})",
                        preset.morphs.len(),
                        preset.clothing.len(),
                        preset.hair.len()
                    );
                    // 現在のモーフ一覧に一致する名前/IDがあればウェイト適用
                    for pm in &preset.morphs {
                        for (asset, weight) in &mut self.morphs {
                            if asset.meta.id == pm.name || asset.meta.display_name == pm.name {
                                *weight = pm.value.clamp(asset.meta.min, asset.meta.max);
                                self.dirty_mesh = true;
                            }
                        }
                    }
                    self.preset_summary = Some(ActivePresetSummary {
                        label: entry_name.to_string(),
                        morph_count: preset.morphs.len(),
                        clothing_count: preset.clothing.len(),
                        hair_count: preset.hair.len(),
                        texture_count: preset.textures.len(),
                        scene: None,
                    });
                }
                Err(e) => self.status_message = format!("プリセット解析エラー: {e}"),
            }
        }
    }

    fn load_morphs_from_var(&mut self, from_nested: bool, limit: usize) {
        let (entries, var_bytes_opt, path_opt) = if from_nested {
            let Some(idx) = &self.nested_var_index else {
                return;
            };
            (
                idx.entries_with_ext("vmi")
                    .into_iter()
                    .map(str::to_string)
                    .collect::<Vec<_>>(),
                Some(self.nested_var_bytes.clone()),
                None,
            )
        } else if let Some(archive) = &self.loaded_archive {
            (
                archive.vmi_entries.clone(),
                None,
                Some(archive.path.clone()),
            )
        } else {
            return;
        };

        let mut loaded = Vec::new();
        for vmi_entry in entries.into_iter().take(limit) {
            let vmb_entry = format!("{}.vmb", &vmi_entry[..vmi_entry.len().saturating_sub(4)]);
            let pair = if let Some(ref bytes) = var_bytes_opt {
                let vmi_b = VarPackageIndex::read_entry_from_reader(
                    Cursor::new(bytes.as_slice()),
                    &vmi_entry,
                );
                let vmb_b = VarPackageIndex::read_entry_from_reader(
                    Cursor::new(bytes.as_slice()),
                    &vmb_entry,
                );
                vmi_b.and_then(|vi| vmb_b.map(|vb| (vi, vb)))
            } else if let Some(ref p) = path_opt {
                read_zip_entry(p, &vmi_entry)
                    .and_then(|vi| read_zip_entry(p, &vmb_entry).map(|vb| (vi, vb)))
            } else {
                continue;
            };

            if let Ok((vi, vb)) = pair
                && let Ok(meta) = parse_vmi(&String::from_utf8_lossy(&vi))
                && let Ok(deltas) = parse_vmb(&vb)
            {
                loaded.push((MorphAsset { meta, deltas }, 0.0));
            }
        }

        self.status_message = format!(
            "モーフペア (.vmi+.vmb) を {} 件読み込みました",
            loaded.len()
        );
        self.morphs = loaded;
        self.category_filter = "All".to_string();
        self.dirty_mesh = true;
    }

    fn set_active_mesh(&mut self, mesh: MeshData, morphs: Vec<(MorphAsset, f32)>) {
        self.base_mesh = mesh.clone();
        self.deformed_mesh = mesh;
        self.morphs = morphs;
        self.category_filter = "All".to_string();
        self.camera.focus_on_mesh(&self.deformed_mesh);
        self.dirty_mesh = false;
        self.dirty_render = true;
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

fn index_archive(path: &Path) -> Result<LoadedArchive> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    let mut out = LoadedArchive {
        path: path.to_path_buf(),
        vab_entries: Vec::new(),
        vmi_entries: Vec::new(),
        preset_entries: Vec::new(),
        scene_entries: Vec::new(),
        nested_vars: Vec::new(),
    };

    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name()?.into_owned();
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".vab") {
            out.vab_entries.push(name);
        } else if lower.ends_with(".vmi") {
            out.vmi_entries.push(name);
        } else if lower.ends_with(".vap") || lower.ends_with(".vaj") || lower.ends_with(".vam") {
            out.preset_entries.push(name);
        } else if lower.contains("saves/scene/") && lower.ends_with(".json") {
            out.scene_entries.push(name);
        } else if lower.ends_with(".var") {
            out.nested_vars.push(name);
        }
    }
    out.vab_entries.sort();
    out.nested_vars.sort();
    Ok(out)
}

fn read_zip_entry(zip_path: &Path, entry_name: &str) -> Result<Vec<u8>> {
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    let mut entry = archive.by_name(entry_name)?;
    let mut buf = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut buf)?;
    Ok(buf)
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
        // ドラッグ＆ドロップされたファイルを即座に読み込む
        let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first) = dropped.into_iter().next() {
            self.open_path(first);
        }

        egui::Panel::top("top_status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("vam-viewer");
                ui.separator();
                if ui.button("アーカイブを開く (.var / .zip / .vab)").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("VaM / Archive", &["var", "zip", "vab"])
                        .pick_file()
                {
                    self.open_path(path);
                }
                if ui.button("カメラをフィット").clicked() {
                    self.camera.focus_on_mesh(&self.deformed_mesh);
                    self.dirty_render = true;
                }
                if ui.button("プロキシに戻す").clicked() {
                    let proxy = MeshData::sample_head_proxy();
                    let morphs = build_demo_morphs(&proxy.vertices);
                    self.set_active_mesh(proxy, morphs);
                    self.status_message = "デモ用プロキシメッシュに戻しました".to_string();
                }
                ui.separator();
                ui.label(format!(
                    "頂点: {} / 三角形: {}",
                    self.deformed_mesh.vertices.len(),
                    self.deformed_mesh.indices.len() / 3
                ));
            });
            ui.small(&self.status_message);
        });

        egui::Panel::left("asset_morph_panel")
            .default_size(340.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    // 1. 開いているアーカイブブラウザ
                    if let Some(archive) = self.loaded_archive.clone() {
                        ui.collapsing(
                            format!(
                                "読込アーカイブ: {}",
                                archive
                                    .path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("archive")
                            ),
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.label("フィルタ:");
                                    ui.text_edit_singleline(&mut self.asset_search);
                                });
                                let q = self.asset_search.to_ascii_lowercase();

                                if !archive.vab_entries.is_empty() {
                                    ui.label(format!(
                                        "直接 .vab ({} 件):",
                                        archive.vab_entries.len()
                                    ));
                                    for vab in archive
                                        .vab_entries
                                        .iter()
                                        .filter(|n| {
                                            q.is_empty() || n.to_ascii_lowercase().contains(&q)
                                        })
                                        .take(40)
                                    {
                                        let short = Path::new(vab)
                                            .file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or(vab);
                                        if ui
                                            .button(format!("[VAB] {short}"))
                                            .on_hover_text(vab)
                                            .clicked()
                                        {
                                            self.load_vab_from_archive(vab, false);
                                        }
                                    }
                                }

                                if !archive.vmi_entries.is_empty()
                                    && ui
                                        .button(format!(
                                            "直接 .vmi を読込 ({} 件/上限200)",
                                            archive.vmi_entries.len()
                                        ))
                                        .clicked()
                                {
                                    self.load_morphs_from_var(false, 200);
                                }

                                if !archive.scene_entries.is_empty() {
                                    ui.label(format!(
                                        "シーン JSON ({} 件):",
                                        archive.scene_entries.len()
                                    ));
                                    for sc in &archive.scene_entries {
                                        if ui.button(format!("[Scene] {sc}")).clicked() {
                                            self.load_preset_or_scene(sc, false);
                                        }
                                    }
                                }

                                if !archive.nested_vars.is_empty() {
                                    ui.separator();
                                    ui.label(format!(
                                        "ネスト .var ({} 件):",
                                        archive.nested_vars.len()
                                    ));
                                    egui::ScrollArea::vertical()
                                        .id_salt("nested_vars_scroll")
                                        .max_height(160.0)
                                        .show(ui, |ui| {
                                            for nv in archive.nested_vars.iter().filter(|n| {
                                                q.is_empty() || n.to_ascii_lowercase().contains(&q)
                                            }) {
                                                let short = Path::new(nv)
                                                    .file_name()
                                                    .and_then(|s| s.to_str())
                                                    .unwrap_or(nv);
                                                let selected = self.selected_nested_var.as_deref()
                                                    == Some(nv.as_str());
                                                if ui
                                                    .selectable_label(selected, short)
                                                    .on_hover_text(nv)
                                                    .clicked()
                                                {
                                                    self.select_nested_var(nv);
                                                }
                                            }
                                        });
                                }
                            },
                        );

                        if let Some(nested) = self.nested_var_index.clone() {
                            ui.collapsing(
                                format!(
                                    "選択中 .var: {}.{}",
                                    nested.meta.creator_name, nested.meta.package_name
                                ),
                                |ui| {
                                    let vabs = nested.entries_with_ext("vab");
                                    if !vabs.is_empty() {
                                        ui.label(format!(".vab メッシュ/髪 ({} 件):", vabs.len()));
                                        for vab in vabs.iter().take(40) {
                                            let short = Path::new(vab)
                                                .file_name()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or(vab);
                                            if ui
                                                .button(format!("[VAB] {short}"))
                                                .on_hover_text(*vab)
                                                .clicked()
                                            {
                                                self.load_vab_from_archive(vab, true);
                                            }
                                        }
                                    }

                                    let vmis = nested.entries_with_ext("vmi");
                                    if !vmis.is_empty()
                                        && ui
                                            .button(format!(
                                                "この .var の .vmi を読込 ({} 件/上限200)",
                                                vmis.len()
                                            ))
                                            .clicked()
                                    {
                                        self.load_morphs_from_var(true, 200);
                                    }

                                    let scenes: Vec<String> = nested
                                        .entries
                                        .iter()
                                        .filter(|e| {
                                            let l = e.to_ascii_lowercase();
                                            l.contains("saves/scene/") && l.ends_with(".json")
                                        })
                                        .cloned()
                                        .collect();
                                    for sc in &scenes {
                                        if ui.button(format!("[Scene] {sc}")).clicked() {
                                            self.load_preset_or_scene(sc, true);
                                        }
                                    }

                                    let vaps = nested.entries_with_ext("vap");
                                    if !vaps.is_empty() {
                                        ui.label(format!(".vap プリセット ({} 件):", vaps.len()));
                                        for vp in vaps.iter().take(15) {
                                            let short = Path::new(vp)
                                                .file_name()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or(vp);
                                            if ui
                                                .button(format!("[Preset] {short}"))
                                                .on_hover_text(*vp)
                                                .clicked()
                                            {
                                                self.load_preset_or_scene(vp, true);
                                            }
                                        }
                                    }
                                },
                            );
                        }
                        ui.separator();
                    }

                    // 2. プリセット/シーン解析サマリ
                    if let Some(summary) = &self.preset_summary {
                        ui.collapsing(format!("解析結果: {}", summary.label), |ui| {
                            ui.label(format!(
                                "モーフ: {} / 衣装: {} / 髪: {} / テクスチャ: {}",
                                summary.morph_count,
                                summary.clothing_count,
                                summary.hair_count,
                                summary.texture_count
                            ));
                            if let Some(scene) = &summary.scene {
                                for p in &scene.persons {
                                    ui.label(format!(
                                        "• Person '{}' ({:?}): モーフ {} / 衣装 {} / 髪 {}",
                                        p.atom_id,
                                        p.preset.character,
                                        p.preset.morphs.len(),
                                        p.preset.clothing.len(),
                                        p.preset.hair.len()
                                    ));
                                }
                            }
                        });
                        ui.separator();
                    }

                    // 3. ローカル VaM 環境スキャン
                    ui.collapsing("VaM ローカル環境", |ui| {
                        ui.label("VaM ルートフォルダ:");
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut self.vam_path_input);
                            if ui.button("選択...").clicked()
                                && let Some(dir) = rfd::FileDialog::new().pick_folder()
                            {
                                self.vam_path_input = dir.display().to_string();
                                self.scan_vam_directory();
                            }
                        });
                        if ui.button("ディレクトリ検証 & .var スキャン").clicked() {
                            self.scan_vam_directory();
                        }
                        if !self.var_packages.is_empty() {
                            ui.label(format!("検出済み .var: {} 件", self.var_packages.len()));
                            let mut clicked_var: Option<(usize, PathBuf)> = None;
                            for (idx, pkg) in self.var_packages.iter().take(30).enumerate() {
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
                                    clicked_var = Some((idx, pkg.path.clone()));
                                }
                            }
                            if let Some((idx, p)) = clicked_var {
                                self.selected_var_idx = Some(idx);
                                self.open_path(p);
                            }
                        }
                    });

                    ui.separator();
                    ui.heading(format!("モーフ管理 ({} 件)", self.morphs.len()));
                    ui.horizontal(|ui| {
                        ui.label("検索:");
                        ui.text_edit_singleline(&mut self.morph_search);
                    });
                    let categories: BTreeSet<String> = self
                        .morphs
                        .iter()
                        .map(|(m, _)| {
                            if m.meta.group.is_empty() {
                                "Uncategorized".to_string()
                            } else {
                                m.meta.group.clone()
                            }
                        })
                        .collect();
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
                                for cat in &categories {
                                    ui.selectable_value(
                                        &mut self.category_filter,
                                        cat.clone(),
                                        cat,
                                    );
                                }
                            });
                    });

                    let query = self.morph_search.to_ascii_lowercase();
                    let mut reset_clicked = false;
                    for (morph, weight) in self.morphs.iter_mut().take(100) {
                        let group = if morph.meta.group.is_empty() {
                            "Uncategorized"
                        } else {
                            morph.meta.group.as_str()
                        };
                        if self.category_filter != "All" && group != self.category_filter {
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
                    ui.collapsing("ライティング / 表示設定", |ui| {
                        if ui
                            .checkbox(&mut self.double_sided, "両面描画 (Double-sided)")
                            .changed()
                        {
                            self.dirty_render = true;
                        }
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
                    if ui.button("現在のメッシュを .obj へ保存...").clicked()
                        && let Some(out_path) = rfd::FileDialog::new()
                            .set_file_name(format!("{}.obj", self.deformed_mesh.name))
                            .add_filter("Wavefront OBJ", &["obj"])
                            .save_file()
                    {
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
                            double_sided: self.double_sided,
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

/// OS のシステムフォントから日本語フォントを検出し、`egui` のフォールバックフォントへ組み込む。
fn build_japanese_font_definitions() -> Option<(PathBuf, egui::FontDefinitions)> {
    let mut dirs = Vec::new();
    if let Ok(windir) = std::env::var("WINDIR") {
        dirs.push(PathBuf::from(windir).join("Fonts"));
    }
    dirs.push(PathBuf::from(r"C:\Windows\Fonts"));
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(local_app_data)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    // Linux/macOS 環境でも動作を試みる場合の標準パス
    dirs.push(PathBuf::from("/usr/share/fonts"));
    dirs.push(PathBuf::from("/System/Library/Fonts"));

    let candidates = [
        "YuGothM.ttc",
        "YuGothR.ttc",
        "meiryo.ttc",
        "BIZ-UDGothicR.ttc",
        "msgothic.ttc",
        "NotoSansJP-VF.ttf",
        "Hiragino Sans GB.ttc",
    ];

    for dir in &dirs {
        for name in &candidates {
            let candidate = dir.join(name);
            if candidate.is_file()
                && let Ok(bytes) = std::fs::read(&candidate)
            {
                let mut fonts = egui::FontDefinitions::default();
                let font_key = "jp_system_font".to_owned();
                fonts.font_data.insert(
                    font_key.clone(),
                    Arc::new(egui::FontData::from_owned(bytes)),
                );

                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push(font_key.clone());
                fonts
                    .families
                    .entry(egui::FontFamily::Monospace)
                    .or_default()
                    .push(font_key);

                return Some((candidate, fonts));
            }
        }
    }
    None
}

fn configure_japanese_fonts(ctx: &egui::Context) {
    match build_japanese_font_definitions() {
        Some((path, fonts)) => {
            ctx.set_fonts(fonts);
            info!("日本語フォントを読み込みました: {}", path.display());
        }
        None => {
            warn!("日本語システムフォントが見つからなかったため既定フォントを使用します");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_japanese_font_is_discovered_and_registered() {
        if cfg!(windows) {
            let (path, fonts) = build_japanese_font_definitions()
                .expect("Windows 環境では日本語システムフォントが検出される必要があります");
            assert!(path.exists());
            assert!(fonts.font_data.contains_key("jp_system_font"));
            let prop = fonts.families.get(&egui::FontFamily::Proportional).unwrap();
            assert!(prop.iter().any(|k| k == "jp_system_font"));

            let ctx = egui::Context::default();
            ctx.set_fonts(fonts);
            let mut kanji_w = 0.0;
            let mut missing_w = 0.0;
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                let fid = egui::FontId::proportional(16.0);
                kanji_w = ui.fonts_mut(|f| f.glyph_width(&fid, '漢'));
                // 存在しない私用領域文字はフォールバックの豆腐幅になるため、漢字幅と区別できる
                missing_w = ui.fonts_mut(|f| f.glyph_width(&fid, '\u{FFFF}'));
            });
            assert!(kanji_w > 0.0);
            assert!((kanji_w - missing_w).abs() > 0.1);
        }
    }
}
