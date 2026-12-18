//! Rigid equipment is addressed by inventory kind and animation action.
//! Authoring coordinates are right handed, in meters relative to a rig joint.
mod motion;
use super::{CaptureMesh, Result, outfit::Attachment};
use native_engine::{
    inventory::{DefinitionId, ItemId},
    rig::Affine,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bank {
    pub schema: u8,
    pub models: Vec<Model>,
    held_sha256: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Model {
    pub kind: DefinitionId,
    pub action: String,
    pub shape: Attachment,
    pub hand: Socket,
    pub parts: Option<motion::Parts>,
    pub sprint: Option<[String; 2]>,
    pub stow: [Option<Socket>; 2],
}
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Socket {
    pub joint: usize,
    offset: [f32; 3],
    rotation: [f32; 4],
}
impl Socket {
    fn matrix(self, mesh: &CaptureMesh) -> Result<Forward> {
        let joint = mesh.joint_in_mesh(self.joint)?;
        let local = Affine::from_trs(self.offset, self.rotation, [1.; 3])?;
        let scale = mesh.attachment_scale(self.joint)?;
        Ok(Forward::new(joint, scale, local))
    }
}

/// Visible parts only. A singular local transform never enters the skeleton.
struct Forward(glam::Mat4);

impl Forward {
    fn new(joint: Affine, scale: [f32; 3], local: Affine) -> Self {
        let matrix = |a: Affine| glam::Mat4::from_cols_array(&a.to_cols());
        Self(matrix(joint) * glam::Mat4::from_scale(scale.into()) * matrix(local))
    }

    fn transform_point(&self, v: [f32; 3]) -> Result<[f32; 3]> {
        let result = self.0.transform_point3(v.into());
        if !result.is_finite() {
            return Err("Invalid attachment position".into());
        }
        Ok(result.to_array())
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Loadout {
    pub held: Option<(ItemId, DefinitionId)>,
    pub weapons: [Option<(ItemId, DefinitionId)>; 2],
}
#[derive(Default)]
pub(crate) struct Gear {
    pub active: Loadout,
    pub models: Vec<Model>,
    pub hand_indices: Vec<u32>,
    motion: Option<motion::Motion>,
}
impl Model {
    pub fn copies(&self) -> usize {
        1 + self.stow.iter().flatten().count()
    }
}
impl Bank {
    pub fn validate(&self, mesh: &CaptureMesh) -> Result<()> {
        // Keep the fixed position stream within 96 KiB beyond clothing.
        if !matches!(
            (self.schema, self.held_sha256.is_some()),
            (1, false) | (2, true)
        ) || self.models.is_empty()
            || self.models.len() > 256
            || self
                .models
                .iter()
                .map(|m| m.shape.vertices.len() * m.copies())
                .sum::<usize>()
                > 8192
            || self
                .models
                .iter()
                .map(|m| m.shape.indices.len() * m.copies())
                .sum::<usize>()
                > 24576
        {
            return Err("Invalid equipment budget or schema".into());
        }
        let mut kinds = std::collections::BTreeSet::new();
        for m in &self.models {
            let s = &m.shape;
            if !kinds.insert(m.kind)
                || s.vertices.is_empty()
                || if s.uv.is_empty() {
                    s.colors.len() != s.vertices.len()
                } else {
                    !s.colors.is_empty()
                        || s.uv.len() != s.vertices.len()
                        || s.uv.iter().flatten().any(|v| !(0.0..512.).contains(v))
                }
                || s.vertices
                    .iter()
                    .flatten()
                    .any(|v| !v.is_finite() || v.abs() > 4.)
                || s.indices.is_empty()
                || !s.indices.len().is_multiple_of(3)
                || s.indices.iter().any(|&i| i as usize >= s.vertices.len())
            {
                return Err("Invalid equipment mesh".into());
            }
            if !s.uv.is_empty() {
                for tri in s.indices.as_chunks::<3>().0 {
                    let page = |i: u32| s.uv[i as usize].map(|v| v >= 256.);
                    if page(tri[0]) != page(tri[1]) || page(tri[0]) != page(tri[2]) {
                        return Err("Triangle crosses material pages".into());
                    }
                }
            }
            for socket in std::iter::once(m.hand).chain(m.stow.into_iter().flatten()) {
                if socket.offset.iter().any(|v| !v.is_finite() || v.abs() > 4.)
                    || (socket.rotation.iter().map(|v| v * v).sum::<f32>() - 1.).abs() > 0.001
                {
                    return Err("Invalid socket transform".into());
                }
                socket.matrix(mesh)?;
            }
        }
        Ok(())
    }
}
impl Gear {
    pub(super) fn install(
        &mut self,
        mut bank: Bank,
        profile: &std::path::Path,
        slot: impl Fn(&str) -> Result<(usize, u32)>,
    ) -> Result<()> {
        self.motion = motion::Motion::bind(&mut bank, profile, slot)?;
        self.models = bank.models;
        Ok(())
    }

    pub(super) fn sample_parts(&mut self, phase: Option<(usize, f32)>) -> Result<()> {
        if let Some(motion) = &self.motion
            && let Some((_, kind)) = self.active.held
            && let Some(model) = self
                .models
                .iter_mut()
                .find(|m| m.kind == kind && m.parts.is_some())
        {
            motion.sample(model, phase)?;
        }
        Ok(())
    }

    /// Hand geometry precedes holsters in the index stream. A weapon present
    /// twice has two independent holsters. Only the drawn instance leaves its slot.
    pub fn placements(&self, hands: bool) -> impl Iterator<Item = (&Model, Option<Socket>)> {
        self.models
            .iter()
            .map(|m| {
                (
                    m,
                    self.active
                        .held
                        .filter(|(_, k)| *k == m.kind)
                        .map(|_| m.hand),
                )
            })
            .chain(self.models.iter().flat_map(move |m| {
                m.stow.iter().enumerate().filter_map(move |(slot, s)| {
                    let socket = (*s)?;
                    let weapon = self.active.weapons[slot];
                    let visible = !hands
                        && weapon != self.active.held
                        && weapon.is_some_and(|(_, k)| k == m.kind);
                    Some((m, visible.then_some(socket)))
                })
            }))
    }
    pub fn sample(&self, mesh: &CaptureMesh, hands: bool, out: &mut Vec<[f32; 3]>) -> Result<()> {
        for (m, socket) in self.placements(hands) {
            if let Some(socket) = socket {
                let matrix = socket.matrix(mesh)?;
                for &v in &m.shape.vertices {
                    out.push(matrix.transform_point(v)?);
                }
            } else {
                out.resize(out.len() + m.shape.vertices.len(), [0.; 3]);
            }
        }
        Ok(())
    }

    pub fn inspect(
        &self,
        mesh: &CaptureMesh,
        display: &mut Vec<(DefinitionId, Attachment)>,
    ) -> Result<()> {
        let mut count = 0;
        for (m, socket) in self.placements(false) {
            let Some(socket) = socket else { continue };
            let matrix = socket.matrix(mesh)?;
            if display.len() <= count {
                display.push((m.kind, m.shape.clone()));
            }
            if display[count].0 != m.kind {
                display[count] = (m.kind, m.shape.clone());
            }
            for (dst, &v) in display[count].1.vertices.iter_mut().zip(&m.shape.vertices) {
                *dst = matrix.transform_point(v)?;
            }
            count += 1;
        }
        display.truncate(count);
        Ok(())
    }
}

#[test]
fn signed_scale_affects_socket_offset_before_joint_translation() {
    let at = |x| Affine::from_trs([x, 0., 0.], [0., 0., 0., 1.], [1.; 3]).unwrap();
    for x in [-1., 0., 0.5, 1.] {
        let matrix = Forward::new(at(10.), [x, 1., 1.], at(3.));
        assert_eq!(
            matrix.transform_point([1., 2., 3.]).unwrap(),
            [10. + 4. * x, 2., 3.]
        );
    }
}
