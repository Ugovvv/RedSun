//! Skeleton evaluation, clip sampling and CPU skinning.

use crate::math::{Mat4, Trs, nlerp};
use crate::model::MeshData;

/// One joint of a skeleton.
#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    /// Joint (bone) name.
    pub name: String,
    /// Index of the parent joint, `None` for roots.
    pub parent: Option<usize>,
    /// Local rest transform.
    pub rest: Trs,
    /// Inverse bind matrix.
    pub inverse_bind: Mat4,
    /// For roots: rest-pose world matrix of the non-joint ancestors; identity otherwise.
    pub base: Mat4,
}

/// A joint hierarchy. `order` lists joint indices parents-first.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton {
    /// Joints in glTF joint order (the order mesh `joints` indices refer to).
    pub joints: Vec<Joint>,
    /// Joint indices sorted so every parent precedes its children.
    pub order: Vec<usize>,
}

impl Skeleton {
    /// The rest pose.
    #[must_use]
    pub fn rest_pose(&self) -> Vec<Trs> {
        self.joints.iter().map(|j| j.rest).collect()
    }

    /// Skinning matrices (`world * inverse_bind`) for a pose of local transforms.
    ///
    /// # Panics
    ///
    /// Panics if `pose.len()` differs from the joint count.
    #[must_use]
    pub fn joint_matrices(&self, pose: &[Trs]) -> Vec<Mat4> {
        assert_eq!(pose.len(), self.joints.len(), "pose/joint count mismatch");
        let mut world = vec![Mat4::IDENTITY; self.joints.len()];
        for &i in &self.order {
            let joint = &self.joints[i];
            let parent = joint.parent.map_or(joint.base, |p| world[p]);
            world[i] = parent.mul(&pose[i].matrix());
        }
        world
            .iter()
            .zip(&self.joints)
            .map(|(w, j)| w.mul(&j.inverse_bind))
            .collect()
    }
}

/// Which transform component a channel drives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Path {
    /// Translation.
    Translation,
    /// Rotation (quaternion).
    Rotation,
    /// Scale.
    Scale,
}

/// How keys are interpolated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interpolation {
    /// Linear (spherical-ish `nlerp` for rotations).
    Linear,
    /// Hold the previous key.
    Step,
}

/// Animation of one component of one joint.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    /// Target joint index.
    pub joint: usize,
    /// Driven component.
    pub path: Path,
    /// Interpolation mode.
    pub interpolation: Interpolation,
    /// Key times in seconds, strictly increasing.
    pub times: Vec<f32>,
    /// Key values (`xyz` for translation/scale, `xyzw` for rotation; unused lanes are 0).
    pub values: Vec<[f32; 4]>,
}

/// A named animation clip.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    /// Clip name.
    pub name: String,
    /// Time of the first key over all channels.
    pub start: f32,
    /// Length in seconds (last key minus first key).
    pub duration: f32,
    /// Channels.
    pub channels: Vec<Channel>,
}

impl Clip {
    /// Samples the clip at `time` seconds from its start. Looping wraps; otherwise the time is clamped.
    /// Joints without a channel keep their rest transform.
    #[must_use]
    pub fn sample(&self, skeleton: &Skeleton, time: f32, looping: bool) -> Vec<Trs> {
        let local = if self.duration <= 0.0 {
            0.0
        } else if looping {
            time - (time / self.duration).floor() * self.duration
        } else {
            time.clamp(0.0, self.duration)
        };
        let t = self.start + local;
        let mut pose = skeleton.rest_pose();
        for ch in &self.channels {
            let Some(target) = pose.get_mut(ch.joint) else {
                continue;
            };
            let v = ch.value_at(t);
            match ch.path {
                Path::Translation => target.translation = [v[0], v[1], v[2]],
                Path::Rotation => target.rotation = v,
                Path::Scale => target.scale = [v[0], v[1], v[2]],
            }
        }
        pose
    }
}

impl Channel {
    fn value_at(&self, time: f32) -> [f32; 4] {
        let count = self.times.len();
        if count == 0 {
            return [0.0, 0.0, 0.0, 1.0];
        }
        if time <= self.times[0] {
            return self.values[0];
        }
        if time >= self.times[count - 1] {
            return self.values[count - 1];
        }
        let next = self.times.partition_point(|&k| k <= time);
        let prev = next - 1;
        if self.interpolation == Interpolation::Step {
            return self.values[prev];
        }
        let span = self.times[next] - self.times[prev];
        let frac = if span > 0.0 {
            (time - self.times[prev]) / span
        } else {
            0.0
        };
        let (from, to) = (self.values[prev], self.values[next]);
        if self.path == Path::Rotation {
            nlerp(from, to, frac)
        } else {
            [
                from[0] + (to[0] - from[0]) * frac,
                from[1] + (to[1] - from[1]) * frac,
                from[2] + (to[2] - from[2]) * frac,
                0.0,
            ]
        }
    }
}

/// Linear-blend skinning of one mesh. Returns posed positions and unit normals.
///
/// Meshes without skinning data, or joint indices outside `matrices`, are returned unchanged
/// for the affected vertices.
#[must_use]
pub fn skin_mesh(mesh: &MeshData, matrices: &[Mat4]) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    if !mesh.is_skinned() {
        return (mesh.positions.clone(), mesh.normals.clone());
    }
    let mut positions = Vec::with_capacity(mesh.positions.len());
    let mut normals = Vec::with_capacity(mesh.positions.len());
    for (i, (p, n)) in mesh.positions.iter().zip(&mesh.normals).enumerate() {
        let (joints, weights) = (mesh.joints[i], mesh.weights[i]);
        let (mut sp, mut sn, mut total) = ([0.0_f32; 3], [0.0_f32; 3], 0.0_f32);
        for k in 0..4 {
            let w = weights[k];
            let Some(m) = matrices.get(usize::from(joints[k])) else {
                continue;
            };
            if w <= 0.0 {
                continue;
            }
            let (tp, tn) = (m.transform_point(*p), m.transform_vector(*n));
            for a in 0..3 {
                sp[a] += tp[a] * w;
                sn[a] += tn[a] * w;
            }
            total += w;
        }
        if total <= 0.0 {
            positions.push(*p);
            normals.push(*n);
            continue;
        }
        let len = (sn[0] * sn[0] + sn[1] * sn[1] + sn[2] * sn[2]).sqrt();
        positions.push([sp[0] / total, sp[1] / total, sp[2] / total]);
        normals.push(if len > 0.0 {
            [sn[0] / len, sn[1] / len, sn[2] / len]
        } else {
            *n
        });
    }
    (positions, normals)
}
