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
    pub(super) levels_sha256: Option<String>,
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
    pub(super) selected: Option<usize>,
    capacity: usize,
    stowed: Vec<(usize, usize, Socket)>,
    motion: Option<motion::Motion>,
    pub(super) packed: Option<crate::held_upload::HeldUpload>,
    pub(super) draw_slots: Vec<usize>,
    pub(super) sizes: Vec<[usize; 2]>,
}
impl Bank {
    // All UVs and indices are resident. Per frame only the holsters and
    // one item can be visible, so budget each stream independently.
    fn fits_budget(&self, len: fn(&Attachment) -> usize, live: usize, resident: usize) -> bool {
        let (mut holsters, mut largest, mut total) = (0usize, 0usize, 0usize);
        for m in &self.models {
            let count = len(&m.shape);
            largest = largest.max(count);
            holsters =
                holsters.saturating_add(count.saturating_mul(m.stow.iter().flatten().count()));
            total = total.saturating_add(count);
        }
        holsters.saturating_add(largest) <= live && holsters.saturating_add(total) <= resident
    }

    pub fn validate(&self, mesh: &CaptureMesh) -> Result<()> {
        // Keep the fixed position stream within 96 KiB beyond clothing.
        if !matches!(
            (
                self.schema,
                self.held_sha256.is_some(),
                self.levels_sha256.is_some()
            ),
            (1, false, false) | (2, true, false) | (3, true, true)
        ) || self.models.is_empty()
            || self.models.len() > 256
            || !self.fits_budget(|s| s.vertices.len(), 8192, 65_536)
            || !self.fits_budget(|s| s.indices.len(), 24_576, 150_000)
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
        self.capacity = bank
            .models
            .iter()
            .map(|m| m.shape.vertices.len())
            .max()
            .unwrap_or(0);
        self.stowed = bank
            .models
            .iter()
            .enumerate()
            .flat_map(|(i, m)| {
                m.stow
                    .into_iter()
                    .enumerate()
                    .filter_map(move |(slot, s)| s.map(|socket| (i, slot, socket)))
            })
            .collect();
        self.packed = match bank.levels_sha256 {
            Some(pin) => Some(
                self.motion
                    .as_ref()
                    .ok_or("Missing motion bank")?
                    .pack(profile, &pin)?,
            ),
            None => None,
        };
        // Old attachments and rigid equipment precede the deduplicated item ranges.
        // Animation selection stays in definition order even when two IDs share one mesh.
        let legacy = |m: &&Model| self.packed.is_none() || m.parts.is_none();
        self.sizes = bank
            .models
            .iter()
            .filter(legacy)
            .map(|m| [m.shape.vertices.len(), m.shape.indices.len()])
            .collect();
        let base = self.sizes.len();
        if let Some(pack) = &self.packed {
            self.sizes.extend_from_slice(pack.sizes());
        }
        let mut next = 0;
        for model in &bank.models {
            let draw = if let (Some(pack), Some(_)) = (&self.packed, &model.parts) {
                let slot = base + pack.slot(model.kind)?;
                if self.sizes[slot] != [model.shape.vertices.len(), model.shape.indices.len()] {
                    return Err("Held material range and pose disagree".into());
                }
                slot
            } else {
                next += 1;
                next - 1
            };
            self.draw_slots.push(draw);
        }
        self.models = bank.models;
        Ok(())
    }

    pub(super) fn draw_slot(&self) -> Option<usize> {
        self.selected.map(|i| self.draw_slots[i])
    }
    pub(super) fn sample_parts(&mut self, phase: Option<(usize, f32)>) -> Result<()> {
        if let Some(motion) = &self.motion
            && let Some(i) = self.selected
            && self.models[i].parts.is_some()
        {
            motion.sample(&mut self.models[i], phase)?;
        }
        Ok(())
    }

    pub(super) fn hand_offset(&self) -> usize {
        self.stowed
            .iter()
            .map(|&(i, _, _)| self.models[i].shape.vertices.len())
            .sum()
    }
    pub(super) fn pose_vertices(&self) -> usize {
        self.hand_offset() + self.capacity
    }

    /// A weapon present twice has two independent holsters.
    /// Only the drawn instance leaves its slot.
    pub(super) fn holsters(&self, hands: bool) -> impl Iterator<Item = (&Model, Option<Socket>)> {
        self.stowed.iter().map(move |&(i, slot, socket)| {
            let m = &self.models[i];
            let weapon = self.active.weapons[slot];
            let visible =
                !hands && weapon != self.active.held && weapon.is_some_and(|(_, k)| k == m.kind);
            (m, visible.then_some(socket))
        })
    }

    fn hand(&self) -> Option<(&Model, Option<Socket>)> {
        self.selected.map(|i| {
            let m = &self.models[i];
            (m, Some(m.hand))
        })
    }

    pub fn sample(&self, mesh: &CaptureMesh, hands: bool, out: &mut Vec<[f32; 3]>) -> Result<()> {
        for (m, socket) in self.holsters(hands).chain(self.hand()) {
            if let Some(socket) = socket {
                let matrix = socket.matrix(mesh)?;
                for &v in &m.shape.vertices {
                    out.push(matrix.transform_point(v)?);
                }
            } else {
                out.resize(out.len() + m.shape.vertices.len(), [0.; 3]);
            }
        }
        // A shorter model never inherits positions from the previous one.
        let written = self
            .selected
            .map_or(0, |i| self.models[i].shape.vertices.len());
        out.resize(out.len() + (self.capacity - written), [0.; 3]);
        Ok(())
    }

    pub fn inspect(
        &self,
        mesh: &CaptureMesh,
        display: &mut Vec<(DefinitionId, Attachment)>,
    ) -> Result<()> {
        let mut count = 0;
        for (m, socket) in self.hand().into_iter().chain(self.holsters(false)) {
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
