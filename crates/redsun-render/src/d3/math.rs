//! Minimal 3D math. Only `+ - * /`, `sqrt` and `floor` are used so results are
//! bit-identical across platforms (no libm `sin`/`cos`).

use std::ops::{Add, Mul, Neg, Sub};

/// Three-component vector. World axes: X right, Y up, Z forward.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// Z component.
    pub z: f32,
}

impl Vec3 {
    /// Creates a vector.
    #[must_use]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// Dot product.
    #[must_use]
    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    /// Cross product.
    #[must_use]
    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    /// Unit vector in the same direction; the zero vector stays zero.
    #[must_use]
    pub fn normalized(self) -> Self {
        let length = self.dot(self).sqrt();
        if length > 0.0 {
            self * (1.0 / length)
        } else {
            self
        }
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, scale: f32) -> Self {
        Self::new(self.x * scale, self.y * scale, self.z * scale)
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

/// Pi.
pub const PI: f32 = std::f32::consts::PI;

/// Sine and cosine of an angle in radians, from a polynomial (deterministic).
#[must_use]
pub fn sin_cos(angle: f32) -> (f32, f32) {
    (sin(angle), sin(angle + PI / 2.0))
}

fn sin(angle: f32) -> f32 {
    let turns = ((angle + PI) / (2.0 * PI)).floor();
    let mut x = angle - turns * 2.0 * PI;
    if x > PI / 2.0 {
        x = PI - x;
    } else if x < -PI / 2.0 {
        x = -PI - x;
    }
    let x2 = x * x;
    x * (1.0
        - x2 / 6.0 * (1.0 - x2 / 20.0 * (1.0 - x2 / 42.0 * (1.0 - x2 / 72.0 * (1.0 - x2 / 110.0)))))
}

/// Rotates around the Y axis (positive turns +Z toward +X).
#[must_use]
pub fn rotate_y(v: Vec3, angle: f32) -> Vec3 {
    let (s, c) = sin_cos(angle);
    Vec3::new(v.x * c + v.z * s, v.y, -v.x * s + v.z * c)
}

/// Rotates around the X axis.
#[must_use]
pub fn rotate_x(v: Vec3, angle: f32) -> Vec3 {
    let (s, c) = sin_cos(angle);
    Vec3::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_cos_is_close_to_the_true_values() {
        for step in -40_i16..=40 {
            let angle = f32::from(step) * 0.37;
            let (s, c) = sin_cos(angle);
            assert!(
                (s - f64::from(angle).sin() as f32).abs() < 2e-5,
                "sin {angle}"
            );
            assert!(
                (c - f64::from(angle).cos() as f32).abs() < 2e-5,
                "cos {angle}"
            );
        }
    }

    #[test]
    fn rotations_preserve_length_and_turn_the_right_way() {
        let forward = Vec3::new(0.0, 0.0, 1.0);
        let turned = rotate_y(forward, PI / 2.0);
        assert!((turned.x - 1.0).abs() < 1e-5 && turned.z.abs() < 1e-5);
        let up = rotate_x(Vec3::new(0.0, 1.0, 0.0), PI / 2.0);
        assert!((up.z - 1.0).abs() < 1e-5);
    }
}
