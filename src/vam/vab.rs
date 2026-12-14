use byteorder::{LittleEndian, ReadBytesExt};
use glam::Vec3;
use std::collections::HashMap;
use std::io::{Cursor, Read};

use crate::cache::{MeshData, Vertex};
use crate::error::{Result, ViewerError};

/// `.vab` バイナリ内に格納されているストア種別。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VabStoreKind {
    DazMesh { version: String },
    RuntimeHairGeometryCreator { version: String },
    Other { store_type: String, version: String },
}

/// `.vab` ヘッダ解析結果。
#[derive(Debug, Clone)]
pub struct VabHeader {
    pub dynamic_store_version: String,
    pub kind: VabStoreKind,
}

/// C# `BinaryWriter.Write(string)` の 7-bit 可変長エンコード文字列を読み取る。
fn read_7bit_string(cursor: &mut Cursor<&[u8]>) -> Result<String> {
    let mut len: usize = 0;
    let mut shift = 0u32;
    loop {
        let byte = cursor.read_u8()?;
        len |= ((byte & 0x7f) as usize) << shift;
        if (byte & 0x80) == 0 {
            break;
        }
        shift += 7;
        if shift >= 35 {
            return Err(ViewerError::InvalidFormat(
                ".vab 7-bit 文字列長が不正です".to_string(),
            ));
        }
    }

    let pos = cursor.position() as usize;
    let slice = cursor.get_ref();
    let end = pos
        .checked_add(len)
        .ok_or_else(|| ViewerError::InvalidFormat(".vab 文字列長オーバーフロー".to_string()))?;
    if end > slice.len() {
        return Err(ViewerError::BinaryBounds {
            context: ".vab 文字列データ".to_string(),
            required: end,
            actual: slice.len(),
        });
    }
    let mut buf = vec![0u8; len];
    cursor.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// `.vab` 先頭ヘッダを解析し、`DAZMesh` か `RuntimeHairGeometryCreator` かを判定する。
pub fn inspect_vab_header(bytes: &[u8]) -> Result<(VabHeader, usize)> {
    let mut cursor = Cursor::new(bytes);
    let magic = read_7bit_string(&mut cursor)?;
    if magic != "DynamicStore" {
        return Err(ViewerError::InvalidFormat(format!(
            ".vab マジックヘッダ不一致: {magic:?}"
        )));
    }
    let dynamic_store_version = read_7bit_string(&mut cursor)?;

    // RuntimeHairGeometryCreator 系は先頭に 0x01 フラグが入るケースがある
    let pos = cursor.position() as usize;
    if bytes.get(pos) == Some(&0x01) {
        cursor.set_position((pos + 1) as u64);
    }

    let store_type = read_7bit_string(&mut cursor)?;
    let store_ver = read_7bit_string(&mut cursor)?;
    let kind = match store_type.as_str() {
        "DAZMesh" => VabStoreKind::DazMesh { version: store_ver },
        "RuntimeHairGeometryCreator" => {
            VabStoreKind::RuntimeHairGeometryCreator { version: store_ver }
        }
        _ => VabStoreKind::Other {
            store_type,
            version: store_ver,
        },
    };

    Ok((
        VabHeader {
            dynamic_store_version,
            kind,
        },
        cursor.position() as usize,
    ))
}

#[derive(Debug, Clone)]
struct MeshPoly {
    verts: Vec<u32>,
}

fn read_poly_list(
    cursor: &mut Cursor<&[u8]>,
    count: usize,
    max_index: usize,
) -> Result<Vec<MeshPoly>> {
    let mut polys = Vec::with_capacity(count);
    for _ in 0..count {
        let _mat_idx = cursor.read_i32::<LittleEndian>()?;
        let cp_count = cursor.read_i32::<LittleEndian>()?;
        if !(3..=4).contains(&cp_count) {
            return Err(ViewerError::InvalidFormat(format!(
                ".vab 非対応ポリゴン頂点数: {cp_count}"
            )));
        }
        let mut verts = Vec::with_capacity(cp_count as usize);
        for _ in 0..cp_count {
            let idx = cursor.read_i32::<LittleEndian>()?;
            if idx < 0 || (idx as usize) >= max_index {
                return Err(ViewerError::InvalidFormat(format!(
                    ".vab 頂点インデックス範囲外: {idx} (上限 {max_index})"
                )));
            }
            verts.push(idx as u32);
        }
        polys.push(MeshPoly { verts });
    }
    Ok(polys)
}

/// `.vab`（VaM独自バイナリメッシュ / 髪型）をパースして `MeshData` へ変換する。
/// - `DAZMesh` 1.0: 頂点・UV・ポリゴンを抽出し法線を自動計算する。
/// - `RuntimeHairGeometryCreator` 1.0 / 1.1: ガイドストランド点列をリボン帯メッシュへ変換する。
pub fn parse_vab(bytes: &[u8], fallback_name: &str) -> Result<MeshData> {
    let (header, body_offset) = inspect_vab_header(bytes)?;
    match &header.kind {
        VabStoreKind::DazMesh { .. } => parse_dazmesh_body(bytes, body_offset, fallback_name),
        VabStoreKind::RuntimeHairGeometryCreator { .. } => {
            parse_hair_body(bytes, body_offset, fallback_name)
        }
        VabStoreKind::Other {
            store_type,
            version,
        } => Err(ViewerError::InvalidFormat(format!(
            "未対応の .vab ストア種別 ({store_type} v{version}): {fallback_name}"
        ))),
    }
}

fn parse_dazmesh_body(bytes: &[u8], body_offset: usize, fallback_name: &str) -> Result<MeshData> {
    let mut cursor = Cursor::new(bytes);
    cursor.set_position(body_offset as u64);

    let _geometry_id = read_7bit_string(&mut cursor)?;
    let mesh_name = read_7bit_string(&mut cursor)?;
    let _asset_name = read_7bit_string(&mut cursor)?;
    let _sub_mesh_name = read_7bit_string(&mut cursor)?;

    let num_verts = cursor.read_u32::<LittleEndian>()? as usize;
    let mut positions = Vec::with_capacity(num_verts);
    for _ in 0..num_verts {
        let x = cursor.read_f32::<LittleEndian>()?;
        let y = cursor.read_f32::<LittleEndian>()?;
        let z = cursor.read_f32::<LittleEndian>()?;
        positions.push([x, y, z]);
    }

    let num_materials = cursor.read_u32::<LittleEndian>()? as usize;
    for _ in 0..num_materials {
        let _mat_name = read_7bit_string(&mut cursor)?;
    }

    let num_polys = cursor.read_u32::<LittleEndian>()? as usize;
    let base_polys = read_poly_list(&mut cursor, num_polys, positions.len())?;

    let uv_poly_start = cursor.position();
    for _ in 0..num_polys {
        let _mat_idx = cursor.read_i32::<LittleEndian>()?;
        let cp_count = cursor.read_i32::<LittleEndian>()?;
        if !(3..=4).contains(&cp_count) {
            return Err(ViewerError::InvalidFormat(format!(
                ".vab 非対応UVポリゴン頂点数: {cp_count}"
            )));
        }
        for _ in 0..cp_count {
            let _ = cursor.read_i32::<LittleEndian>()?;
        }
    }

    let num_uvs = cursor.read_u32::<LittleEndian>()? as usize;
    let mut uvs = Vec::with_capacity(num_uvs);
    for _ in 0..num_uvs {
        let u = cursor.read_f32::<LittleEndian>()?;
        let v = cursor.read_f32::<LittleEndian>()?;
        uvs.push([u, v]);
    }

    cursor.set_position(uv_poly_start);
    let uv_polys = read_poly_list(&mut cursor, num_polys, uvs.len().max(1))?;

    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut vertex_map: HashMap<(u32, u32), u32> = HashMap::new();
    let mut accum_normals: Vec<Vec3> = Vec::new();

    for (bp, up) in base_polys.iter().zip(uv_polys.iter()) {
        let mut corner_indices = Vec::with_capacity(bp.verts.len());
        for (&p_idx, &u_idx) in bp.verts.iter().zip(up.verts.iter()) {
            let key = (p_idx, u_idx);
            let out_idx = if let Some(&existing) = vertex_map.get(&key) {
                existing
            } else {
                let new_idx = vertices.len() as u32;
                vertex_map.insert(key, new_idx);
                vertices.push(Vertex {
                    position: positions[p_idx as usize],
                    normal: [0.0, 1.0, 0.0],
                    uv: uvs.get(u_idx as usize).copied().unwrap_or([0.0, 0.0]),
                });
                accum_normals.push(Vec3::ZERO);
                new_idx
            };
            corner_indices.push(out_idx);
        }

        let triangles: &[(usize, usize, usize)] = if corner_indices.len() == 4 {
            &[(0, 1, 2), (0, 2, 3)]
        } else {
            &[(0, 1, 2)]
        };

        for &(a, b, c) in triangles {
            let ia = corner_indices[a];
            let ib = corner_indices[b];
            let ic = corner_indices[c];
            indices.extend_from_slice(&[ia, ib, ic]);

            let pa = Vec3::from_array(vertices[ia as usize].position);
            let pb = Vec3::from_array(vertices[ib as usize].position);
            let pc = Vec3::from_array(vertices[ic as usize].position);
            let face_normal = (pb - pa).cross(pc - pa);
            accum_normals[ia as usize] += face_normal;
            accum_normals[ib as usize] += face_normal;
            accum_normals[ic as usize] += face_normal;
        }
    }

    for (v, n) in vertices.iter_mut().zip(accum_normals.into_iter()) {
        let normalized = n.normalize_or(Vec3::Y);
        v.normal = normalized.to_array();
    }

    let name = if mesh_name.is_empty() {
        fallback_name.to_string()
    } else {
        mesh_name
    };
    Ok(MeshData {
        name,
        vertices,
        indices,
    })
}

fn parse_hair_body(bytes: &[u8], body_offset: usize, fallback_name: &str) -> Result<MeshData> {
    let mut cursor = Cursor::new(bytes);
    cursor.set_position(body_offset as u64);

    let scalp_name = read_7bit_string(&mut cursor)?;
    let _seg_count = cursor.read_u32::<LittleEndian>()?;
    let _seg_len = cursor.read_f32::<LittleEndian>()?;
    let _flag = cursor.read_u8()?;
    let mask_count = cursor.read_u32::<LittleEndian>()? as usize;

    let after_mask = (cursor.position() as usize)
        .checked_add(mask_count)
        .ok_or_else(|| {
            ViewerError::InvalidFormat(".vab(Hair) マスク長オーバーフロー".to_string())
        })?;
    if after_mask > bytes.len() {
        return Err(ViewerError::BinaryBounds {
            context: ".vab(Hair) スカルプマスク".to_string(),
            required: after_mask,
            actual: bytes.len(),
        });
    }
    cursor.set_position(after_mask as u64);

    let table_count = cursor.read_u32::<LittleEndian>()? as usize;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let half_w = 0.0025_f32;

    for _ in 0..table_count {
        let _scalp_idx = cursor.read_u32::<LittleEndian>()?;
        let point_count = cursor.read_u32::<LittleEndian>()? as usize;
        if point_count == 0 {
            continue;
        }

        let needed = (cursor.position() as usize)
            .checked_add(point_count.saturating_mul(12))
            .ok_or_else(|| {
                ViewerError::InvalidFormat(".vab(Hair) ストランド長オーバーフロー".to_string())
            })?;
        if needed > bytes.len() {
            return Err(ViewerError::BinaryBounds {
                context: ".vab(Hair) ストランド頂点".to_string(),
                required: needed,
                actual: bytes.len(),
            });
        }

        let mut strand_pts = Vec::with_capacity(point_count);
        for _ in 0..point_count {
            let x = cursor.read_f32::<LittleEndian>()?;
            let y = cursor.read_f32::<LittleEndian>()?;
            let z = cursor.read_f32::<LittleEndian>()?;
            let p = Vec3::new(x, y, z);
            // パディング用のゼロ点や無効点を除外する
            if p.is_finite() && p.length_squared() > 1e-5 {
                strand_pts.push(p);
            }
        }

        if strand_pts.len() < 2 {
            continue;
        }

        let base_vert = vertices.len() as u32;
        let len = strand_pts.len();
        for (i, &p) in strand_pts.iter().enumerate() {
            let tangent = if i + 1 < len {
                (strand_pts[i + 1] - p).normalize_or(Vec3::Y)
            } else {
                (p - strand_pts[i - 1]).normalize_or(Vec3::Y)
            };
            let mut side = tangent.cross(Vec3::Z);
            if side.length_squared() < 1e-6 {
                side = tangent.cross(Vec3::X);
            }
            let side = side.normalize_or(Vec3::X);
            let normal = tangent.cross(side).normalize_or(Vec3::Y).to_array();
            let v_coord = i as f32 / (len - 1) as f32;

            vertices.push(Vertex {
                position: (p - side * half_w).to_array(),
                normal,
                uv: [0.0, v_coord],
            });
            vertices.push(Vertex {
                position: (p + side * half_w).to_array(),
                normal,
                uv: [1.0, v_coord],
            });
        }

        for i in 0..(len as u32 - 1) {
            let a = base_vert + i * 2;
            let b = a + 1;
            let c = a + 2;
            let d = a + 3;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    let name = if scalp_name.is_empty() {
        fallback_name.to_string()
    } else {
        format!("{fallback_name} ({scalp_name})")
    };
    Ok(MeshData {
        name,
        vertices,
        indices,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use byteorder::WriteBytesExt;

    fn write_7bit_str(buf: &mut Vec<u8>, s: &str) {
        let mut len = s.len();
        loop {
            let mut b = (len & 0x7f) as u8;
            len >>= 7;
            if len > 0 {
                b |= 0x80;
            }
            buf.push(b);
            if len == 0 {
                break;
            }
        }
        buf.extend_from_slice(s.as_bytes());
    }

    #[test]
    fn parse_dazmesh_vab_quad_and_tri() {
        let mut raw = Vec::new();
        for s in [
            "DynamicStore",
            "1.0",
            "DAZMesh",
            "1.0",
            "geo",
            "test_mesh",
            "asset",
            "sub",
        ] {
            write_7bit_str(&mut raw, s);
        }
        raw.write_u32::<LittleEndian>(4).unwrap();
        for p in [
            [0.0f32, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ] {
            for c in p {
                raw.write_f32::<LittleEndian>(c).unwrap();
            }
        }
        raw.write_u32::<LittleEndian>(1).unwrap();
        write_7bit_str(&mut raw, "mat0");
        raw.write_u32::<LittleEndian>(1).unwrap();
        for val in [0i32, 4, 0, 1, 2, 3] {
            raw.write_i32::<LittleEndian>(val).unwrap();
        }
        for val in [0i32, 4, 0, 1, 2, 3] {
            raw.write_i32::<LittleEndian>(val).unwrap();
        }
        raw.write_u32::<LittleEndian>(4).unwrap();
        for uv in [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] {
            for c in uv {
                raw.write_f32::<LittleEndian>(c).unwrap();
            }
        }

        let mesh = parse_vab(&raw, "fallback").unwrap();
        assert_eq!(mesh.name, "test_mesh");
        assert_eq!(mesh.vertices.len(), 4);
        assert_eq!(mesh.indices.len(), 6);
    }

    #[test]
    fn parse_hair_vab_builds_strand_ribbons() {
        let mut raw = Vec::new();
        write_7bit_str(&mut raw, "DynamicStore");
        write_7bit_str(&mut raw, "1.0");
        raw.push(0x01);
        write_7bit_str(&mut raw, "RuntimeHairGeometryCreator");
        write_7bit_str(&mut raw, "1.1");
        write_7bit_str(&mut raw, "TestScalp");
        raw.write_u32::<LittleEndian>(3).unwrap();
        raw.write_f32::<LittleEndian>(0.02).unwrap();
        raw.push(0x00);
        raw.write_u32::<LittleEndian>(2).unwrap();
        raw.extend_from_slice(&[1, 0]);
        raw.write_u32::<LittleEndian>(2).unwrap();
        // strand 0: 3 points
        raw.write_u32::<LittleEndian>(0).unwrap();
        raw.write_u32::<LittleEndian>(3).unwrap();
        for p in [[0.0f32, 1.7, 0.1], [0.0, 1.65, 0.12], [0.0, 1.6, 0.12]] {
            for c in p {
                raw.write_f32::<LittleEndian>(c).unwrap();
            }
        }
        // strand 1: empty
        raw.write_u32::<LittleEndian>(1).unwrap();
        raw.write_u32::<LittleEndian>(0).unwrap();

        let (hdr, _) = inspect_vab_header(&raw).unwrap();
        assert_eq!(
            hdr.kind,
            VabStoreKind::RuntimeHairGeometryCreator {
                version: "1.1".to_string()
            }
        );

        let mesh = parse_vab(&raw, "bangs").unwrap();
        assert!(mesh.name.contains("TestScalp"));
        assert_eq!(mesh.vertices.len(), 6); // 3 points * 2 ribbon vertices
        assert_eq!(mesh.indices.len(), 12); // 2 segments * 2 tris * 3
    }
}
