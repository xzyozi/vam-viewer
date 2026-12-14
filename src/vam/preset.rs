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

/// プリセットから抽出した衣装・髪型などの装着アイテム参照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetWearableRef {
    pub id: String,
    pub internal_id: String,
    pub enabled: bool,
}

/// `.vap` / `.vaj` / `.vam` の共通解析結果。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ParsedPreset {
    pub character: Option<String>,
    pub morphs: Vec<PresetMorphWeight>,
    pub textures: Vec<PresetTextureRef>,
    pub clothing: Vec<PresetWearableRef>,
    pub hair: Vec<PresetWearableRef>,
}

/// シーン JSON（`Saves/scene/*.json`）に含まれる `Person` Atom 単位の解析結果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenePerson {
    pub atom_id: String,
    pub preset: ParsedPreset,
}

/// VaM シーン JSON の解析結果。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ParsedScene {
    pub total_atoms: usize,
    pub persons: Vec<ScenePerson>,
}

/// VaM シーン JSON（`Saves/scene/*.json`）を解析し、登場する全 `Person` Atom の構成を抽出する。
pub fn parse_scene_json(json_str: &str) -> Result<ParsedScene> {
    let root: Value = match serde_json::from_str(json_str) {
        Ok(v) => v,
        Err(_) => {
            let sanitized = sanitize_relaxed_json(json_str);
            serde_json::from_str(&sanitized)?
        }
    };

    let mut scene = ParsedScene::default();
    let Some(atoms) = root.get("atoms").and_then(Value::as_array) else {
        return Ok(scene);
    };
    scene.total_atoms = atoms.len();

    for atom in atoms {
        let atom_type = atom.get("type").and_then(Value::as_str).unwrap_or_default();
        if atom_type != "Person" {
            continue;
        }
        let atom_id = atom
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("Person")
            .to_string();
        let mut preset = ParsedPreset::default();
        if let Some(storables) = atom.get("storables").and_then(Value::as_array) {
            for storable in storables {
                extract_geometry_fields(storable, &mut preset);
                extract_textures_from_storable(storable, &mut preset.textures);
            }
        }
        scene.persons.push(ScenePerson { atom_id, preset });
    }

    Ok(scene)
}

/// VaM プリセット JSON（`.vap` / `.vaj` / `.vam`）を解析し、キャラクター・モーフ・衣装・髪・テクスチャパスを抽出する。
/// 手編集されたファイルで SimpleJSON 由来の末尾カンマや `}` `{` 間のカンマ欠損がある場合はフォールバック整形して再試行する。
pub fn parse_preset_json(json_str: &str) -> Result<ParsedPreset> {
    let root: Value = match serde_json::from_str(json_str) {
        Ok(v) => v,
        Err(_) => {
            let sanitized = sanitize_relaxed_json(json_str);
            serde_json::from_str(&sanitized)?
        }
    };
    let mut parsed = ParsedPreset::default();

    if let Some(storables) = root.get("storables").and_then(Value::as_array) {
        for storable in storables {
            extract_geometry_fields(storable, &mut parsed);
            extract_textures_from_storable(storable, &mut parsed.textures);
        }
    } else {
        extract_geometry_fields(&root, &mut parsed);
        extract_textures_from_storable(&root, &mut parsed.textures);
    }

    Ok(parsed)
}

/// 文字列リテラルの外側にある末尾カンマ（`, }` / `, ]`）除去と、`}`/`]` と `{`/`[` 間の欠損カンマ補完を行う。
fn sanitize_relaxed_json(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut no_trailing = String::with_capacity(input.len());
    let mut in_str = false;
    let mut escaped = false;
    let mut i = 0;

    while i < bytes.len() {
        let ch = input[i..].chars().next().unwrap();
        let ch_len = ch.len_utf8();

        if in_str {
            no_trailing.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            i += ch_len;
            continue;
        }

        if ch == '"' {
            in_str = true;
            no_trailing.push(ch);
            i += ch_len;
            continue;
        }

        if ch == ',' {
            // 次に出現する非空白文字が ']' または '}' ならこのカンマは末尾カンマなのでスキップ
            let rest = &input[i + ch_len..];
            if let Some(next_non_ws) = rest.chars().find(|c| !c.is_whitespace())
                && (next_non_ws == ']' || next_non_ws == '}')
            {
                i += ch_len;
                continue;
            }
        }

        no_trailing.push(ch);
        i += ch_len;
    }

    // `}` / `]` の直後に空白のみで `{` / `[` が続く箇所へ `,` を補完
    let mut out = String::with_capacity(no_trailing.len());
    let mut prev_non_ws: Option<char> = None;
    in_str = false;
    escaped = false;

    for ch in no_trailing.chars() {
        if in_str {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }

        if ch == '"' {
            in_str = true;
            out.push(ch);
            prev_non_ws = Some('"');
            continue;
        }

        if !ch.is_whitespace() {
            if matches!(prev_non_ws, Some('}' | ']')) && matches!(ch, '{' | '[') {
                out.push(',');
            }
            prev_non_ws = Some(ch);
        }
        out.push(ch);
    }

    out
}

fn extract_geometry_fields(storable: &Value, parsed: &mut ParsedPreset) {
    if parsed.character.is_none()
        && let Some(ch) = storable.get("character").and_then(Value::as_str)
        && !ch.is_empty()
    {
        parsed.character = Some(ch.to_string());
    }

    if let Some(morphs) = storable.get("morphs").and_then(Value::as_array) {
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
                parsed.morphs.push(PresetMorphWeight { uid, name, value });
            }
        }
    }

    extract_wearables(storable, "clothing", &mut parsed.clothing);
    extract_wearables(storable, "hair", &mut parsed.hair);
}

fn extract_wearables(storable: &Value, key: &str, out: &mut Vec<PresetWearableRef>) {
    let Some(items) = storable.get(key).and_then(Value::as_array) else {
        return;
    };
    for item in items {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let internal_id = item
            .get("internalId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let enabled = item
            .get("enabled")
            .and_then(|v| {
                v.as_bool()
                    .or_else(|| v.as_str().map(|s| s.eq_ignore_ascii_case("true")))
            })
            .unwrap_or(true);

        if !id.is_empty() || !internal_id.is_empty() {
            out.push(PresetWearableRef {
                id,
                internal_id,
                enabled,
            });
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
    fn parses_vap_morphs_wearables_and_textures() {
        let sample = r#"{
            "storables": [
                {
                    "id": "geometry",
                    "character": "Female 1",
                    "clothing": [
                        { "id": "SELF:/Custom/Clothing/test.vam", "internalId": "Test:Item", "enabled": "true" }
                    ],
                    "hair": [
                        { "id": "SELF:/Custom/Hair/bangs.vam", "internalId": "Author:Bangs", "enabled": "false" }
                    ],
                    "morphs": [
                        { "uid": "SELF:/Custom/Morphs/Smile.vmi", "name": "Smile", "value": "0.65" },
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
        assert_eq!(result.character.as_deref(), Some("Female 1"));
        assert_eq!(result.clothing.len(), 1);
        assert!(result.clothing[0].enabled);
        assert_eq!(result.hair.len(), 1);
        assert!(!result.hair[0].enabled);
        assert_eq!(result.morphs.len(), 2);
        assert_eq!(result.morphs[0].name, "Smile");
        assert!((result.morphs[0].value - 0.65).abs() < 1e-5);
        assert!((result.morphs[1].value - (-0.25)).abs() < 1e-5);
        assert_eq!(result.textures.len(), 1);
        assert_eq!(result.textures[0].slot, "faceDiffuseUrl");
    }

    #[test]
    fn parses_relaxed_json_with_trailing_comma_and_missing_comma() {
        let relaxed = r#"{
            "components": [
                { "type": "DAZMesh" },
            ],
            "storables": [
                { "id": "geometry", "morphs": [{ "uid": "A", "value": "0.5" }] }
                { "id": "textures", "faceDiffuseUrl": "test.png" }
            ]
        }"#;
        let result = parse_preset_json(relaxed).unwrap();
        assert_eq!(result.morphs.len(), 1);
        assert_eq!(result.textures.len(), 1);
    }

    #[test]
    fn parses_scene_json_persons() {
        let scene_json = r#"{
            "atoms": [
                { "id": "WindowCamera", "type": "WindowCamera", "storables": [] },
                {
                    "id": "gyaru",
                    "type": "Person",
                    "storables": [
                        {
                            "id": "geometry",
                            "character": "Female 1",
                            "morphs": [{ "uid": "Smile", "value": "0.8" }]
                        }
                    ]
                }
            ]
        }"#;
        let scene = parse_scene_json(scene_json).unwrap();
        assert_eq!(scene.total_atoms, 2);
        assert_eq!(scene.persons.len(), 1);
        assert_eq!(scene.persons[0].atom_id, "gyaru");
        assert_eq!(scene.persons[0].preset.morphs.len(), 1);
    }
}
