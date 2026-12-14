use byteorder::{LittleEndian, ReadBytesExt};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

use crate::cache::Vertex;
use crate::error::{Result, ViewerError};

/// `.vmi`（JSONメタデータ）の定義。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VmiMetadata {
    pub id: String,
    pub display_name: String,
    pub group: String,
    pub region: String,
    pub min: f32,
    pub max: f32,
    pub num_deltas: u32,
    pub is_pose_control: bool,
}

/// 単一頂点に対するXYZ変位デルタ。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MorphDelta {
    pub vertex_index: u32,
    pub delta: [f32; 3],
}

/// `.vmi` と `.vmb` を統合したモーフデータ。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MorphAsset {
    pub meta: VmiMetadata,
    pub deltas: Vec<MorphDelta>,
}

/// `.vmi` JSON 文字列をパースする。
pub fn parse_vmi(json_str: &str) -> Result<VmiMetadata> {
    let mut meta: VmiMetadata = serde_json::from_str(json_str)?;
    if meta.max == 0.0 && meta.min == 0.0 {
        meta.min = 0.0;
        meta.max = 1.0;
    }
    Ok(meta)
}

/// `.vmb` バイナリ差分（`u32 count` + `[u32 vertex_index, f32 dx, f32 dy, f32 dz]` * count）をパースする。
/// ※実際のVaM `.vmb` ヘッダ差異は Issue #1 の実データ確認で検証・補正予定。
pub fn parse_vmb(bytes: &[u8]) -> Result<Vec<MorphDelta>> {
    if bytes.len() < 4 {
        return Err(ViewerError::BinaryBounds {
            context: ".vmb ヘッダ(デルタ数)".to_string(),
            required: 4,
            actual: bytes.len(),
        });
    }

    let mut cursor = Cursor::new(bytes);
    let count = cursor.read_u32::<LittleEndian>()? as usize;
    let entry_size = 16usize; // u32 (4) + f32 * 3 (12)
    let required = 4usize
        .checked_add(count.saturating_mul(entry_size))
        .ok_or_else(|| ViewerError::InvalidFormat(".vmb デルタ数オーバーフロー".to_string()))?;

    if bytes.len() < required {
        return Err(ViewerError::BinaryBounds {
            context: ".vmb デルタ配列".to_string(),
            required,
            actual: bytes.len(),
        });
    }

    let mut deltas = Vec::with_capacity(count);
    for _ in 0..count {
        let vertex_index = cursor.read_u32::<LittleEndian>()?;
        let dx = cursor.read_f32::<LittleEndian>()?;
        let dy = cursor.read_f32::<LittleEndian>()?;
        let dz = cursor.read_f32::<LittleEndian>()?;
        deltas.push(MorphDelta {
            vertex_index,
            delta: [dx, dy, dz],
        });
    }
    Ok(deltas)
}

/// ベース頂点群に対して複数モーフ（ウェイト付き）を適用し、変形後の頂点列を返す。
/// 範囲外の頂点インデックスは安全に無視し、パニックを防止する。
pub fn apply_morphs(base: &[Vertex], active_morphs: &[(&[MorphDelta], f32)]) -> Vec<Vertex> {
    let mut deformed = base.to_vec();
    for (deltas, weight) in active_morphs {
        if weight.abs() < 1e-6 {
            continue;
        }
        for d in *deltas {
            if let Some(v) = deformed.get_mut(d.vertex_index as usize) {
                v.position[0] += d.delta[0] * *weight;
                v.position[1] += d.delta[1] * *weight;
                v.position[2] += d.delta[2] * *weight;
            }
        }
    }
    deformed
}

/// テストおよび起動直後のデモ用に、プロキシメッシュを膨張・尖鋭化させるダミーモーフを生成する。
pub fn build_demo_morphs(base: &[Vertex]) -> Vec<(MorphAsset, f32)> {
    let inflate_deltas: Vec<MorphDelta> = base
        .iter()
        .enumerate()
        .map(|(idx, v)| MorphDelta {
            vertex_index: idx as u32,
            delta: [v.normal[0] * 0.25, v.normal[1] * 0.25, v.normal[2] * 0.25],
        })
        .collect();

    let stretch_y_deltas: Vec<MorphDelta> = base
        .iter()
        .enumerate()
        .map(|(idx, v)| MorphDelta {
            vertex_index: idx as u32,
            delta: [0.0, v.position[1] * 0.45, 0.0],
        })
        .collect();

    vec![
        (
            MorphAsset {
                meta: VmiMetadata {
                    id: "Demo_Inflate".to_string(),
                    display_name: "Demo: Inflate (Normal)".to_string(),
                    group: "Demo".to_string(),
                    region: "Head".to_string(),
                    min: -0.5,
                    max: 1.5,
                    num_deltas: inflate_deltas.len() as u32,
                    is_pose_control: false,
                },
                deltas: inflate_deltas,
            },
            0.0,
        ),
        (
            MorphAsset {
                meta: VmiMetadata {
                    id: "Demo_StretchY".to_string(),
                    display_name: "Demo: Stretch Y".to_string(),
                    group: "Demo".to_string(),
                    region: "Head".to_string(),
                    min: -0.5,
                    max: 1.5,
                    num_deltas: stretch_y_deltas.len() as u32,
                    is_pose_control: false,
                },
                deltas: stretch_y_deltas,
            },
            0.0,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use byteorder::WriteBytesExt;

    #[test]
    fn parse_vmb_and_apply_morphs() {
        let mut raw = Vec::new();
        raw.write_u32::<LittleEndian>(1).unwrap();
        raw.write_u32::<LittleEndian>(0).unwrap();
        raw.write_f32::<LittleEndian>(0.5).unwrap();
        raw.write_f32::<LittleEndian>(-0.2).unwrap();
        raw.write_f32::<LittleEndian>(1.0).unwrap();

        let deltas = parse_vmb(&raw).unwrap();
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].vertex_index, 0);

        let base = vec![Vertex {
            position: [1.0, 2.0, 3.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
        }];
        let out = apply_morphs(&base, &[(&deltas, 0.5)]);
        assert!((out[0].position[0] - 1.25).abs() < 1e-6);
        assert!((out[0].position[1] - 1.9).abs() < 1e-6);
        assert!((out[0].position[2] - 3.5).abs() < 1e-6);
    }

    #[test]
    fn parse_vmb_rejects_truncated_buffer() {
        let err = parse_vmb(&[1, 0, 0]).unwrap_err();
        assert!(matches!(err, ViewerError::BinaryBounds { .. }));
    }
}
