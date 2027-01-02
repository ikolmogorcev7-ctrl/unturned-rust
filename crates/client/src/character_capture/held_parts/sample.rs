use super::{
    Action, Error, HeldItem, Result,
    load::Budget,
    manifest::{KEYS, List, NODES, bounded, label, unit},
    require,
};
use glam::{Mat4, Quat};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Channel<V> {
    grid: usize,
    // Absolute value, incoming slope, outgoing slope (per second).
    keys: List<[V; 3], KEYS>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Track {
    pub path: String,
    t: Channel<[f32; 3]>,
    r: Channel<[f32; 4]>,
    s: Channel<[f32; 3]>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Clip {
    pub name: Action,
    pub duration_ticks: u16,
    wrap_code: u8,
    times_s: List<List<f64, KEYS>, 16>,
    pub tracks: List<Track, NODES>,
}
impl<const N: usize> Channel<[f32; N]> {
    fn check(&self, clip: &Clip, cap: f32, budget: &mut Budget) -> Result<()> {
        require(
            self.grid < clip.times_s.len() && self.keys.len() == clip.times_s[self.grid].len(),
            "held channel grid",
        )?;
        for [v, i, o] in self.keys.iter() {
            require(
                bounded(v, cap) && bounded(i, 64.) && bounded(o, 64.),
                "held value or slope",
            )?;
        }
        budget.vec(&self.keys.0)
    }
    fn at(&self, clip: &Clip, index: usize, u: f64) -> [f32; N] {
        let [a, _, da] = self.keys[index];
        if u == 0. {
            return a;
        }
        let [b, db, _] = self.keys[index + 1];
        let time = &clip.times_s[self.grid];
        let dt = time[index + 1] - time[index];
        let h = u * u * (3. - 2. * u);
        std::array::from_fn(|j| {
            let tangent =
                u * (u - 1.) * (u - 1.) * f64::from(da[j]) + u * u * (u - 1.) * f64::from(db[j]);
            ((1. - h) * f64::from(a[j]) + h * f64::from(b[j]) + dt * tangent) as f32
        })
    }
}
impl Clip {
    pub fn check(&self, budget: &mut Budget) -> Result<()> {
        let end = usize::from(self.duration_ticks);
        require(
            self.name != Action::Rest
                && matches!(self.wrap_code, 0 | 8)
                && end > 0
                && end.is_multiple_of(2)
                && end / 2 < KEYS
                && self.times_s.is_empty() == self.tracks.is_empty(),
            "held clip header",
        )?;
        budget.vec(&self.times_s.0)?;
        for grid in self.times_s.iter() {
            require(
                grid.len() == end / 2 + 1
                    && grid[0] == 0.
                    && grid
                        .iter()
                        .enumerate()
                        .all(|(j, t)| (t * 60. - (2 * j) as f64).abs() < 0.0001),
                "held 30 Hz grid",
            )?;
            budget.vec(&grid.0)?;
        }
        budget.vec(&self.tracks.0)?;
        for (i, t) in self.tracks.iter().enumerate() {
            require(
                t.path.len() <= 512
                    && t.path.split('/').all(label)
                    && !self.tracks[..i].iter().any(|other| other.path == t.path),
                "held track path",
            )?;
            budget.charge(t.path.capacity())?;
            t.t.check(self, 1024., budget)?;
            t.r.check(self, 1.001, budget)?;
            t.s.check(self, 8., budget)?;
            require(
                t.r.keys.iter().all(|key| unit(&key[0])),
                "held key rotation",
            )?;
        }
        Ok(())
    }
    fn apply(
        &self,
        bindings: &[Option<u8>],
        tick60: f64,
        local: &mut [Mat4; NODES],
        mut rotations: Option<&mut [Quat; NODES]>,
    ) -> Result<()> {
        let phase = tick60.clamp(0., f64::from(self.duration_ticks)) * 0.5;
        let (i, u) = (phase as usize, phase.fract());
        for (t, node) in self.tracks.iter().zip(bindings) {
            let Some(node) = node else { continue };
            let q = Quat::from_array(t.r.at(self, i, u));
            require(q.length_squared() > 1e-12, "singular held rotation")?;
            // No inverse and no skeletal scale constraint. A part can collapse
            // and then change sign between two positive authored keys.
            let q = q.normalize();
            let index = usize::from(*node);
            if let Some(turns) = rotations.as_deref_mut() {
                turns[index] = q;
            }
            local[index] = Mat4::from_scale_rotation_translation(
                t.s.at(self, i, u).into(),
                q,
                t.t.at(self, i, u).into(),
            );
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HeldPose {
    pub root: Mat4,
    pub particle: Option<ParticlePose>,
}

#[derive(Clone, Copy, Debug)]
pub struct ParticlePose {
    /// Forward transform including signed scale, relative to the selected hook.
    pub hook_from_node: Mat4,
    /// Product of local turns only. Valid even when the matrix is singular.
    pub rotation: Quat,
}

impl HeldItem {
    /// Overwrite exactly vertex_count() XYZs in LOD0 part order, relative to
    /// the selected hook. Fractional ticks use the same 60 Hz clock as hands.
    /// No state is carried across calls. Errors leave the entire slice intact.
    pub fn sample(&self, action: Action, tick60: f64, out: &mut [[f32; 3]]) -> Result<()> {
        self.sample_pose(action, tick60, out).map(|_| ())
    }

    /// One clock and one track evaluation for geometry, the Inspect box and
    /// any emitter. No decomposition, even if a parent shrinks through zero.
    pub fn sample_pose(
        &self,
        action: Action,
        tick60: f64,
        out: &mut [[f32; 3]],
    ) -> Result<HeldPose> {
        self.sample_pose_into(action, tick60, Some(out))
    }

    /// Rigid pages replace the template's mesh, but still follow the whole
    /// validated hierarchy, including signed scales and any particle anchor.
    pub(crate) fn sample_pose_into(
        &self,
        action: Action,
        tick60: f64,
        out: Option<&mut [[f32; 3]]>,
    ) -> Result<HeldPose> {
        require(
            tick60.is_finite() && out.as_ref().is_none_or(|v| v.len() == self.vertex_count()),
            "held sample time or output size",
        )?;
        let mut pose = [Mat4::IDENTITY; NODES];
        for (to, n) in pose.iter_mut().zip(&self.model.nodes) {
            *to = n.rest;
        }
        let mut rotations = self.particle_anchor().map(|anchor| {
            let mut turns = [Quat::IDENTITY; NODES];
            for &(node, q) in &anchor.chain {
                turns[usize::from(node)] = q;
            }
            turns
        });
        if action != Action::Rest {
            let a = self.action(action).ok_or(Error::Unavailable(action))?;
            a.clip
                .playable()?
                .apply(&a.bindings, tick60, &mut pose, rotations.as_mut())?;
        }
        for (i, n) in self.model.nodes.iter().enumerate() {
            if let Some(p) = n.parent {
                pose[i] = pose[usize::from(p)] * pose[i];
            }
            // Also bounds transforming any accepted mesh coordinate (<=1024).
            require(
                pose[i].to_cols_array().iter().all(|x| x.abs() < 1e30),
                "held pose range",
            )?;
        }
        if let Some(out) = out {
            for part in self.parts() {
                let matrix = pose[usize::from(part.node)];
                for (dst, src) in out[part.first_vertex..].iter_mut().zip(&part.mesh.vertices) {
                    *dst = matrix.transform_point3((*src).into()).to_array();
                }
            }
        }
        let particle = self
            .particle_anchor()
            .zip(rotations.as_ref())
            .map(|(anchor, turns)| {
                let rotation = anchor
                    .chain
                    .iter()
                    .rev()
                    .fold(Quat::IDENTITY, |q, &(node, _)| q * turns[usize::from(node)]);
                ParticlePose {
                    hook_from_node: pose[usize::from(anchor.node)],
                    rotation: rotation.normalize(),
                }
            });
        Ok(HeldPose {
            root: pose[0],
            particle,
        })
    }
}
