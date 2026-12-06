//! RedSun Math: thin layer over `glam` (right-handed, Y-up, matching glTF).

pub use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

/// Translation / rotation / scale. Local-space unless stated otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self { Self::IDENTITY }
}

impl Transform {
    pub const IDENTITY: Self = Self { translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE };

    pub fn from_translation(t: Vec3) -> Self { Self { translation: t, ..Self::IDENTITY } }

    pub fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }

    pub fn from_matrix(m: Mat4) -> Self {
        let (scale, rotation, translation) = m.to_scale_rotation_translation();
        Self { translation, rotation, scale }
    }

    /// `parent * self`, i.e. this transform expressed in the parent's parent space.
    pub fn mul_transform(&self, child: &Transform) -> Transform {
        Transform::from_matrix(self.matrix() * child.matrix())
    }
}

/// Axis-aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aabb { pub min: Vec3, pub max: Vec3 }

impl Aabb {
    pub const EMPTY: Self = Self { min: Vec3::splat(f32::INFINITY), max: Vec3::splat(f32::NEG_INFINITY) };
    pub fn extend(&mut self, p: Vec3) { self.min = self.min.min(p); self.max = self.max.max(p); }
    pub fn size(&self) -> Vec3 { self.max - self.min }
    pub fn center(&self) -> Vec3 { (self.min + self.max) * 0.5 }
    pub fn transformed(&self, m: Mat4) -> Aabb {
        let mut out = Aabb::EMPTY;
        for i in 0..8 {
            let c = Vec3::new(
                if i & 1 == 0 { self.min.x } else { self.max.x },
                if i & 2 == 0 { self.min.y } else { self.max.y },
                if i & 4 == 0 { self.min.z } else { self.max.z },
            );
            out.extend(m.transform_point3(c));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transform_matrix_roundtrip() {
        let t = Transform {
            translation: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::from_rotation_y(0.7),
            scale: Vec3::new(2.0, 2.0, 2.0),
        };
        let r = Transform::from_matrix(t.matrix());
        assert!((r.translation - t.translation).length() < 1e-5);
        assert!(r.rotation.angle_between(t.rotation) < 1e-5);
        assert!((r.scale - t.scale).length() < 1e-5);
    }
    #[test]
    fn aabb_transform() {
        let mut b = Aabb::EMPTY;
        b.extend(Vec3::new(-1.0, 0.0, -1.0));
        b.extend(Vec3::new(1.0, 2.0, 1.0));
        let t = b.transformed(Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)));
        assert_eq!(t.center(), Vec3::new(10.0, 1.0, 0.0));
    }
}
