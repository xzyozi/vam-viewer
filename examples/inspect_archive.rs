use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::Path;
use zip::ZipArchive;

use vam_viewer::vam::morph::{parse_vmb, parse_vmi};
use vam_viewer::vam::preset::{parse_preset_json, parse_scene_json};
use vam_viewer::vam::vab::{VabStoreKind, inspect_vab_header, parse_vab};
use vam_viewer::vam::var::VarMeta;

#[derive(Default)]
struct ParseStats {
    vmi_ok: usize,
    vmi_err: usize,
    vmb_ok: usize,
    vmb_err: usize,
    preset_ok: usize,
    preset_err: usize,
    scene_ok: usize,
    scene_persons: usize,
    vab_dazmesh_ok: usize,
    vab_hair_ok: usize,
    vab_err: usize,
    sample_errors: Vec<String>,
}

impl ParseStats {
    fn record_error(&mut self, msg: String) {
        if self.sample_errors.len() < 10 {
            self.sample_errors.push(msg);
        }
    }

    fn inspect_entry(&mut self, name: &str, bytes: &[u8]) {
        let ext = Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();

        match ext.as_str() {
            "vmi" => match std::str::from_utf8(bytes)
                .map_err(|e| e.to_string())
                .and_then(|s| parse_vmi(s).map_err(|e| e.to_string()))
            {
                Ok(_) => self.vmi_ok += 1,
                Err(e) => {
                    self.vmi_err += 1;
                    self.record_error(format!("VMI {name}: {e}"));
                }
            },
            "vmb" => match parse_vmb(bytes) {
                Ok(_) => self.vmb_ok += 1,
                Err(e) => {
                    self.vmb_err += 1;
                    self.record_error(format!("VMB {name}: {e}"));
                }
            },
            "vap" | "vaj" | "vam" => match std::str::from_utf8(bytes)
                .map_err(|e| e.to_string())
                .and_then(|s| parse_preset_json(s).map_err(|e| e.to_string()))
            {
                Ok(_) => self.preset_ok += 1,
                Err(e) => {
                    self.preset_err += 1;
                    self.record_error(format!("PRESET {name}: {e}"));
                }
            },
            "json" if name.to_ascii_lowercase().contains("saves/scene/") => {
                if let Ok(s) = std::str::from_utf8(bytes)
                    && let Ok(scene) = parse_scene_json(s)
                {
                    self.scene_ok += 1;
                    self.scene_persons += scene.persons.len();
                }
            }
            "vab" => match inspect_vab_header(bytes) {
                Ok((hdr, _)) => match hdr.kind {
                    VabStoreKind::DazMesh { .. } => match parse_vab(bytes, name) {
                        Ok(_) => self.vab_dazmesh_ok += 1,
                        Err(e) => {
                            self.vab_err += 1;
                            self.record_error(format!("VAB(DAZMesh) {name}: {e}"));
                        }
                    },
                    VabStoreKind::RuntimeHairGeometryCreator { .. } => {
                        match parse_vab(bytes, name) {
                            Ok(_) => self.vab_hair_ok += 1,
                            Err(e) => {
                                self.vab_err += 1;
                                self.record_error(format!("VAB(Hair) {name}: {e}"));
                            }
                        }
                    }
                    VabStoreKind::Other {
                        store_type,
                        version,
                    } => {
                        self.vab_err += 1;
                        self.record_error(format!("VAB(Other {store_type} {version}) {name}"));
                    }
                },
                Err(e) => {
                    self.vab_err += 1;
                    self.record_error(format!("VAB(Header) {name}: {e}"));
                }
            },
            _ => {}
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Some(target) = env::args().nth(1) else {
        eprintln!("使い方: cargo run --example inspect_archive -- <path/to/archive.zip|.var>");
        std::process::exit(2);
    };

    let path = Path::new(&target);
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;

    let mut outer_exts: BTreeMap<String, usize> = BTreeMap::new();
    let mut inner_exts: BTreeMap<String, usize> = BTreeMap::new();
    let mut var_count = 0usize;
    let mut stats = ParseStats::default();
    let mut var_metas: HashMap<String, usize> = HashMap::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name()?.into_owned();
        let ext = Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{}", e.to_ascii_lowercase()))
            .unwrap_or_else(|| "(none)".to_string());
        *outer_exts.entry(ext.clone()).or_default() += 1;

        if ext == ".var" {
            var_count += 1;
            let mut var_bytes = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut var_bytes)?;
            let mut inner = ZipArchive::new(Cursor::new(var_bytes))?;
            for j in 0..inner.len() {
                let mut ientry = inner.by_index(j)?;
                if ientry.is_dir() {
                    continue;
                }
                let iname = ientry.name()?.into_owned();
                let iext = Path::new(&iname)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| format!(".{}", e.to_ascii_lowercase()))
                    .unwrap_or_else(|| "(none)".to_string());
                *inner_exts.entry(iext.clone()).or_default() += 1;

                if iname == "meta.json" {
                    let mut buf = String::new();
                    if ientry.read_to_string(&mut buf).is_ok()
                        && let Ok(meta) = serde_json::from_str::<VarMeta>(&buf)
                    {
                        *var_metas.entry(meta.creator_name).or_default() += 1;
                    }
                } else if matches!(
                    iext.as_str(),
                    ".vmi" | ".vmb" | ".vap" | ".vaj" | ".vam" | ".vab" | ".json"
                ) {
                    let mut buf = Vec::with_capacity(ientry.size() as usize);
                    ientry.read_to_end(&mut buf)?;
                    stats.inspect_entry(&format!("{name} -> {iname}"), &buf);
                }
            }
        } else if matches!(
            ext.as_str(),
            ".vmi" | ".vmb" | ".vap" | ".vaj" | ".vam" | ".vab"
        ) {
            let mut buf = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut buf)?;
            stats.inspect_entry(&name, &buf);
        }
    }

    eprintln!("=== アーカイブ解析結果: {} ===", path.display());
    eprintln!("外側エントリ種別: {outer_exts:?}");
    eprintln!(
        "ネスト .var 数: {var_count} (クリエイター数: {})",
        var_metas.len()
    );
    eprintln!(".var 内エントリ種別: {inner_exts:?}");
    eprintln!(
        "パーサ検証結果:\n  .vmi: ok={}, err={}\n  .vmb: ok={}, err={}\n  .vap/.vaj/.vam: ok={}, err={}\n  scene .json: ok={} (persons={})\n  .vab: dazmesh_ok={}, hair_ok={}, err={}",
        stats.vmi_ok,
        stats.vmi_err,
        stats.vmb_ok,
        stats.vmb_err,
        stats.preset_ok,
        stats.preset_err,
        stats.scene_ok,
        stats.scene_persons,
        stats.vab_dazmesh_ok,
        stats.vab_hair_ok,
        stats.vab_err
    );
    if !stats.sample_errors.is_empty() {
        eprintln!("サンプルエラー (最大10件):");
        for err in &stats.sample_errors {
            eprintln!("  - {err}");
        }
    }
    Ok(())
}
