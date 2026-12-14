use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::cache::MeshData;
use crate::error::Result;

/// 現在のメッシュ状態を Wavefront OBJ 形式で書き出す。
pub fn export_obj(mesh: &MeshData, dest: impl AsRef<Path>) -> Result<()> {
    let mut out = String::new();
    let _ = writeln!(out, "# Exported by vam-viewer");
    let _ = writeln!(out, "o {}", mesh.name.replace(' ', "_"));

    for v in &mesh.vertices {
        let _ = writeln!(
            out,
            "v {} {} {}",
            v.position[0], v.position[1], v.position[2]
        );
    }
    for v in &mesh.vertices {
        let _ = writeln!(out, "vt {} {}", v.uv[0], v.uv[1]);
    }
    for v in &mesh.vertices {
        let _ = writeln!(out, "vn {} {} {}", v.normal[0], v.normal[1], v.normal[2]);
    }

    for tri in mesh.indices.chunks_exact(3) {
        let a = tri[0] + 1;
        let b = tri[1] + 1;
        let c = tri[2] + 1;
        let _ = writeln!(out, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
    }

    fs::write(dest, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_obj_writes_valid_wavefront_text() {
        let mesh = MeshData::sample_head_proxy();
        let dest = std::env::temp_dir().join("vam_viewer_test_export.obj");
        export_obj(&mesh, &dest).unwrap();
        let text = fs::read_to_string(&dest).unwrap();
        assert!(text.contains("v "));
        assert!(text.contains("f "));
        let _ = fs::remove_file(dest);
    }
}
