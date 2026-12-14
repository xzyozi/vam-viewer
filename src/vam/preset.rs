use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Result;

/// プリセット（`.vap` / `.vaj` / `.vam`）から抽出したモーフ適用エントリ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetMorphWeight {
    pub uid: String,
    pub name: String,
    pub value: f32,
}

/// プリセットから抽出したテクスチャ参照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetTextureRef {
    pub slot: String,
    pub path: String,
}

/// `.vap` / `.vaj` / `.vam` の共通解析結果。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ParsedPreset {
    pub morphs: Vec<PresetMorphWeight>,
    pub textures: Vec<PresetTextureRef>,
}

/// VaM プリセット JSON（`.vap` / `.vaj` / `.vam`）を解析し、モーフ値とテクスチャパスを抽出する。
pub fn parse_preset_json(json_str: &str) -> Result<ParsedPreset> {
    let root: Value = serde_json::from_str(json_str)?;
    let mut parsed = ParsedPreset::default();

    if let Some(storables) = root.get("storables").and_then(Value::as_array) {
        for storable in storables {
            extract_morphs_from_storable(storable, &mut parsed.morphs);
            extract_textures_from_storable(storable, &mut parsed.textures);
        }
    } else {
        // 単一ストアラブル形式やルート直下定義へのフォールバック
        extract_morphs_from_storable(&root, &mut parsed.morphs);
        extract_textures_from_storable(&root, &mut parsed.textures);
    }

    Ok(parsed)
}

fn extract_morphs_from_storable(storable: &Value, out: &mut Vec<PresetMorphWeight>) {
    let Some(morphs) = storable.get("morphs").and_then(Value::as_array) else {
        return;
    };
    for m in morphs {
        let uid = m
            .get("uid")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let name = m
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&uid)
            .to_string();
        let value = m
            .get("value")
            .and_then(|v| {
                v.as_f64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
            })
            .unwrap_or(0.0) as f32;

        if !uid.is_empty() || !name.is_empty() {
            out.push(PresetMorphWeight { uid, name, value });
        }
    }
}

fn extract_textures_from_storable(storable: &Value, out: &mut Vec<PresetTextureRef>) {
    let Some(obj) = storable.as_object() else {
        return;
    };
    for (key, val) in obj {
        if key.to_ascii_lowercase().contains("url")
            && let Some(path) = val.as_str()
            && !path.is_empty()
        {
            out.push(PresetTextureRef {
                slot: key.clone(),
                path: path.to_string(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vap_morphs_and_textures() {
        let sample = r#"{
            "storables": [
                {
                    "id": "geometry",
                    "morphs": [
                        { "uid": "Smile", "name": "Smile", "value": "0.65" },
                        { "uid": "JawWidth", "value": -0.25 }
                    ]
                },
                {
                    "id": "textures",
                    "faceDiffuseUrl": "Creator.Skin.1:/Textures/face.png"
                }
            ]
        }"#;
        let result = parse_preset_json(sample).unwrap();
        assert_eq!(result.morphs.len(), 2);
        assert_eq!(result.morphs[0].name, "Smile");
        assert!((result.morphs[0].value - 0.65).abs() < 1e-5);
        assert!((result.morphs[1].value - (-0.25)).abs() < 1e-5);
        assert_eq!(result.textures.len(), 1);
        assert_eq!(result.textures[0].slot, "faceDiffuseUrl");
    }
}
