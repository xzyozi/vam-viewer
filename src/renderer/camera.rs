use glam::{Mat4, Vec3};

use crate::cache::MeshData;

/// 3D ビューポート用のオービットカメラ。
#[derive(Debug, Clone)]
pub struct OrbitCamera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov_y_radians: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: 0.4,
            pitch: 0.2,
            distance: 3.2,
            fov_y_radians: 45.0_f32.to_radians(),
            near: 0.05,
            far: 100.0,
        }
    }
}

impl OrbitCamera {
    /// カメラのワールド座標を計算する。
    pub fn eye_position(&self) -> Vec3 {
        let cos_p = self.pitch.cos();
        let dir = Vec3::new(
            cos_p * self.yaw.sin(),
            self.pitch.sin(),
            cos_p * self.yaw.cos(),
        );
        self.target + dir * self.distance
    }

    /// ビュー・プロジェクション行列（右手系・wgpu NDC `0..1`, Y-up）を計算する。
    pub fn view_proj(&self, aspect_ratio: f32) -> Mat4 {
        let eye = self.eye_position();
        let view = glam::camera::rh::view::look_at_mat4(eye, self.target, Vec3::Y);
        let proj = glam::camera::rh::proj::directx::perspective(
            self.fov_y_radians,
            aspect_ratio.max(0.1),
            self.near,
            self.far,
        );
        proj * view
    }

    /// ドラッグ量（ピクセル単位の差分）に応じてオービット回転する。
    pub fn orbit(&mut self, delta_x: f32, delta_y: f32) {
        let sensitivity = 0.008;
        self.yaw -= delta_x * sensitivity;
        self.pitch = (self.pitch + delta_y * sensitivity).clamp(-1.5, 1.5);
    }

    /// ドラッグ量に応じてターゲットをパン移動する。
    pub fn pan(&mut self, delta_x: f32, delta_y: f32) {
        let eye = self.eye_position();
        let forward = (self.target - eye).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        let scale = self.distance * 0.0018;
        self.target += (-right * delta_x + up * delta_y) * scale;
    }

    /// ズーム倍率を適用する。
    pub fn zoom(&mut self, scroll_delta: f32) {
        let factor = (1.0 - scroll_delta * 0.0015).clamp(0.5, 1.8);
        self.distance = (self.distance * factor).clamp(0.4, 25.0);
    }

    /// メッシュのバウンディングボックス中心・サイズに合わせてカメラを自動フォーカスする。
    pub fn focus_on_mesh(&mut self, mesh: &MeshData) {
        if mesh.vertices.is_empty() {
            return;
        }
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for v in &mesh.vertices {
            let p = Vec3::from_array(v.position);
            if p.is_finite() {
                min = min.min(p);
                max = max.max(p);
            }
        }
        if !min.is_finite() || !max.is_finite() {
            return;
        }
        self.target = (min + max) * 0.5;
        let radius = ((max - min) * 0.5).length().max(0.05);
        self.distance = (radius * 2.6).clamp(0.15, 25.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbit_camera_pitch_is_clamped_and_zoom_bounded() {
        let mut cam = OrbitCamera::default();
        cam.orbit(0.0, 10_000.0);
        assert!(cam.pitch <= 1.5);
        cam.zoom(10_000.0);
        assert!(cam.distance >= 0.4);
        cam.zoom(-10_000.0);
        assert!(cam.distance <= 25.0);
    }
}
