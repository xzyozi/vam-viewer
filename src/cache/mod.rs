use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::error::{Result, ViewerError};

/// GPU頂点バッファおよびメッシュキャッシュで共通使用する頂点構造体。
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

/// ベース素体または変換後メッシュデータ。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshData {
    pub name: String,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    /// ビューポート初期確認用のプロシージャル簡易メッシュ（分割UV球体ベース）を生成する。
    /// VaM本体アセットを同梱せずに起動直後の描画・モーフ動作確認を可能にするためのもの。
    pub fn sample_head_proxy() -> Self {
        let stacks = 20u32;
        let slices = 28u32;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        for i in 0..=stacks {
            let v = i as f32 / stacks as f32;
            let phi = std::f32::consts::PI * v;
            for j in 0..=slices {
                let u = j as f32 / slices as f32;
                let theta = 2.0 * std::f32::consts::PI * u;

                let nx = phi.sin() * theta.cos();
                let ny = phi.cos();
                let nz = phi.sin() * theta.sin();

                // 頭部らしい縦長プロポーションに軽くスケーリング
                let px = nx * 0.78;
                let py = ny * 1.05;
                let pz = nz * 0.88;

                vertices.push(Vertex {
                    position: [px, py, pz],
                    normal: [nx, ny, nz],
                    uv: [u, v],
                });
            }
        }

        let stride = slices + 1;
        for i in 0..stacks {
            for j in 0..slices {
                let a = i * stride + j;
                let b = a + stride;
                indices.push(a);
                indices.push(b);
                indices.push(a + 1);

                indices.push(b);
                indices.push(b + 1);
                indices.push(a + 1);
            }
        }

        Self {
            name: "SampleProxyMesh (No VaM Asset)".to_string(),
            vertices,
            indices,
        }
    }
}

/// ローカルVaM環境から抽出したベース素体キャッシュのメタ・パス管理。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaseFigureCacheConfig {
    pub vam_root: Option<PathBuf>,
    pub cache_dir: PathBuf,
}

impl BaseFigureCacheConfig {
    pub fn new(cache_dir: impl Into<PathBuf>) -> Self {
        Self {
            vam_root: None,
            cache_dir: cache_dir.into(),
        }
    }

    /// 指定されたパスがVaMルートディレクトリとして妥当か最小検証する。
    pub fn validate_vam_root(path: &Path) -> Result<()> {
        if !path.exists() || !path.is_dir() {
            return Err(ViewerError::InvalidVamDirectory(path.to_path_buf()));
        }
        // VaM環境特有のフォルダ（AddonPackages または Custom または VaM_Data）のいずれかを確認
        let has_marker = ["AddonPackages", "Custom", "VaM_Data"]
            .iter()
            .any(|dir| path.join(dir).is_dir());
        if !has_marker {
            return Err(ViewerError::InvalidVamDirectory(path.to_path_buf()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_proxy_has_valid_indices() {
        let mesh = MeshData::sample_head_proxy();
        assert!(!mesh.vertices.is_empty());
        assert_eq!(mesh.indices.len() % 3, 0);
        let max_idx = *mesh.indices.iter().max().unwrap();
        assert!((max_idx as usize) < mesh.vertices.len());
    }
}
