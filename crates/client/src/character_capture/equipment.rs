//! Rigid equipment is addressed by inventory kind and animation action.
//! Authoring coordinates are right handed, in meters relative to a rig joint.
mod inspect;
mod motion;
mod particles;
pub(crate) mod picking;
mod residency;
use super::{CaptureMesh, Result, outfit::Attachment};
pub(crate) use inspect::{InspectParts, Section};
use native_engine::{
    inventory::{DefinitionId, ItemId},
    rig::Affine,
};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bank {
    pub schema: u8,
    inspect: Option<Vec<picking::Anchor>>,
    pub models: Vec<Model>,
    held_sha256: Option<String>,
    particles: Option<particles::Pins>,
    pub(super) levels_sha256: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Model {
    pub kind: DefinitionId,
    pub action: String,
    #[serde(default)]
    pub shape: Attachment,
    #[serde(skip)]
    compact: Option<[usize; 2]>,
    pub hand: Socket,
    inspect: Option<picking::Forms>,
    pub parts: Option<motion::Parts>,
    pub sprint: Option<[String; 2]>,
    pub stow: [Option<Socket>; 2],
}
impl Model {
    fn uses_bank_mesh(&self, schema: u8) -> Result<bool> {
        if schema != 4 || self.parts.is_none() {
            return Ok(false);
        }
        let s = &self.shape;
        if !s.vertices.is_empty()
            || !s.indices.is_empty()
            || !s.uv.is_empty()
            || !s.colors.is_empty()
        {
            return Err("Compact model cannot override held geometry".into());
        }
        Ok(true)
    }

    pub(super) fn size(&self) -> [usize; 2] {
        self.compact
            .unwrap_or([self.shape.vertices.len(), self.shape.indices.len()])
    }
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
/// Only positions change with the portrait pose. A page already owns its
/// checked UVs and indices, so a portrait can share them, even across slots.
pub(crate) struct InspectPart {
    pub vertices: Vec<[f32; 3]>,
    pub surface: Arc<Attachment>,
}

#[derive(Default)]
pub(super) struct PagePoses {
    pub requests: [Option<u16>; 3],
    pub poses: [Option<(u16, glam::Mat4)>; 3],
}

#[derive(Default)]
pub(crate) struct Gear {
    pub active: Loadout,
    pub(super) paged: [Option<u16>; 3],
    pub(super) shapes: [Option<Arc<Attachment>>; 3],
    anchors: Option<Vec<picking::Anchor>>,
    pose: crate::held_parts::HeldPose,
    pub models: Vec<Model>,
    // Sorted lookup only. GPU ranges keep the authored model order.
    by_kind: Vec<(DefinitionId, usize)>,
    pub(super) selected: Option<usize>,
    capacity: usize,
    // Schema 4 borrows this single buffer only while its model is active.
    scratch: Vec<[f32; 3]>,
    stowed: Vec<(usize, usize, Socket)>,
    motion: Option<residency::Residency>,
    pose_current: bool,
    // prepare_outfit takes this once via its shared reference before upload.
    inspect_parts: std::cell::Cell<Option<InspectParts>>,
    particles: Option<Box<particles::Steam>>,
    pub(super) packed: Option<crate::held_upload::HeldUpload>,
    pub(super) draw_slots: Vec<usize>,
    pub(super) sizes: Vec<[usize; 2]>,
}
impl Bank {
    // All UVs and indices are resident. Per frame only the holsters and
    // one item can be visible, so budget each stream independently.
    fn fits_budget(&self, axis: usize, live: usize, resident: usize) -> bool {
        let (mut holsters, mut largest, mut total) = (0usize, 0usize, 0usize);
        for m in &self.models {
            let count = m.size()[axis];
            largest = largest.max(count);
            holsters =
                holsters.saturating_add(count.saturating_mul(m.stow.iter().flatten().count()));
            // The checked packed ranges below count shared attachments once.
            if self.levels_sha256.is_none() || m.parts.is_none() {
                total = total.saturating_add(count);
            }
        }
        holsters.saturating_add(largest) <= live && holsters.saturating_add(total) <= resident
    }

    fn ranges_fit(&self, sizes: &[[usize; 2]]) -> bool {
        let mut totals = [0usize; 2];
        for size in sizes.iter().copied().chain(
            self.models
                .iter()
                .flat_map(|m| m.stow.iter().flatten().map(|_| m.size())),
        ) {
            for a in 0..2 {
                totals[a] = totals[a].saturating_add(size[a]);
            }
        }
        totals[0] <= 65_536 && totals[1] <= 150_000
    }

    pub fn validate(&self, mesh: &CaptureMesh) -> Result<()> {
        // Keep the fixed position stream within 96 KiB beyond clothing.
        if !matches!(
            (
                self.schema,
                self.held_sha256.is_some(),
                self.levels_sha256.is_some()
            ),
            (1, false, false) | (2, true, false) | (3 | 4, true, true)
        ) || self.models.is_empty()
            || self.models.len() > native_assets::cache::MAX_HELD_MODELS
            || !self.fits_budget(0, 8192, 65_536)
            || !self.fits_budget(1, 24_576, 150_000)
        {
            return Err("Invalid equipment budget or schema".into());
        }
        self.check_inspect(mesh)?;
        let mut kinds = std::collections::BTreeSet::new();
        for m in &self.models {
            let s = &m.shape;
            if !kinds.insert(m.kind) {
                return Err("Duplicate equipment model".into());
            }
            if !m.uses_bank_mesh(self.schema)?
                && (s.vertices.is_empty()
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
                    || s.indices.iter().any(|&i| i as usize >= s.vertices.len()))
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
    pub(super) fn model_index(&self, id: DefinitionId) -> Option<usize> {
        self.by_kind
            .binary_search_by_key(&id, |k| k.0)
            .ok()
            .map(|n| self.by_kind[n].1)
    }

    pub(super) fn prefetch(&mut self, hints: [Option<DefinitionId>; 2]) {
        let ids = hints.map(|id| {
            id.filter(|&k| {
                self.model_index(k)
                    .is_some_and(|i| self.models[i].parts.is_some())
            })
        });
        if let Some(stream) = &mut self.motion {
            stream.prefetch(ids);
        }
    }

    #[cfg(test)]
    pub(super) fn install(
        &mut self,
        bank: Bank,
        profile: &std::path::Path,
        slot: impl Fn(&str) -> Result<(usize, u32)>,
    ) -> Result<()> {
        self.install_with_hints(bank, profile, slot, [None; 2])
    }

    pub(super) fn install_with_hints(
        &mut self,
        bank: Bank,
        profile: &std::path::Path,
        slot: impl Fn(&str) -> Result<(usize, u32)>,
        hints: [Option<DefinitionId>; 2],
    ) -> Result<()> {
        // Installation and retirement (including joining any prior worker)
        // are outside the frame loop. Do not partially replace a good outfit.
        let mut next = Self::default();
        next.install_checked(bank, profile, slot, hints)?;
        *self = next;
        Ok(())
    }

    fn install_checked(
        &mut self,
        mut bank: Bank,
        profile: &std::path::Path,
        slot: impl Fn(&str) -> Result<(usize, u32)>,
        hints: [Option<DefinitionId>; 2],
    ) -> Result<()> {
        let bound = motion::Motion::bind(&mut bank, profile, slot, hints)?;
        if let Some(pins) = &bank.particles {
            let motion = bound.as_ref().ok_or("Missing emitter models")?;
            self.particles = Some(Box::new(pins.install(profile, motion.bank())?));
        }
        // The compact manifest carries no untrusted counts. Charge the real
        // vertex and index ranges from the checked part bank before allocating.
        if !bank.fits_budget(0, 8192, 65_536) || !bank.fits_budget(1, 24_576, 150_000) {
            return Err("Resolved equipment exceeds budget".into());
        }
        self.capacity = bank.models.iter().map(|m| m.size()[0]).max().unwrap_or(0);
        let compact = bank
            .models
            .iter()
            .filter_map(|m| m.compact.map(|v| v[0]))
            .max()
            .unwrap_or(0);
        self.scratch.try_reserve_exact(compact)?;
        if let Some(motion) = &bound {
            for model in &bank.models {
                if let Some([count, _]) = model.compact {
                    self.scratch.resize(count, [0.; 3]);
                    motion.rest(model.kind, &mut self.scratch)?;
                    if self
                        .scratch
                        .iter()
                        .flatten()
                        .any(|v| !v.is_finite() || v.abs() > 4.)
                    {
                        return Err("Invalid compact rest position".into());
                    }
                }
            }
            self.scratch.clear();
        }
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
        self.packed = match bank.levels_sha256.as_ref() {
            Some(pin) => Some(
                bound
                    .as_ref()
                    .ok_or("Missing motion bank")?
                    .pack(profile, pin)?,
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
        if !bank.ranges_fit(&self.sizes) {
            return Err("Resolved equipment ranges exceed budget".into());
        }
        let mut next = 0;
        for model in &bank.models {
            let draw = if let (Some(pack), Some(_)) = (&self.packed, &model.parts) {
                let slot = base + pack.slot(model.kind)?;
                if self.sizes[slot] != model.size() {
                    return Err("Held material range and pose disagree".into());
                }
                slot
            } else {
                next += 1;
                next - 1
            };
            self.draw_slots.push(draw);
        }
        self.anchors = bank.inspect;
        self.models = bank.models;
        self.by_kind.try_reserve_exact(self.models.len())?;
        self.by_kind
            .extend(self.models.iter().enumerate().map(|(i, m)| (m.kind, i)));
        self.by_kind.sort_unstable_by_key(|e| e.0);
        if let Some(full) = bound {
            if self.models.iter().any(|m| m.compact.is_some()) {
                let pack = self.packed.as_ref().ok_or("Missing texture levels")?;
                self.inspect_parts
                    .set(Some(InspectParts::build(full.bank(), pack)?));
            }
            self.motion =
                Some(full.into_stream(bank.held_sha256.ok_or("Missing held index digest")?)?);
        }
        Ok(())
    }

    pub(super) fn select(&mut self, selected: Option<usize>) -> Result<()> {
        let desired =
            selected.and_then(|i| self.models[i].parts.as_ref().map(|_| self.models[i].kind));
        if let Some(stream) = &mut self.motion {
            stream.select(desired);
        }
        self.pose_current = false;
        self.pose = Default::default();
        if self.selected == selected {
            return Ok(());
        }
        if let Some(i) = self.selected
            && self.models[i].compact.is_some()
        {
            self.scratch = std::mem::take(&mut self.models[i].shape.vertices);
        }
        if let Some(i) = selected
            && let Some([count, _]) = self.models[i].compact
        {
            self.scratch.resize(count, [0.; 3]);
            self.models[i].shape.vertices = std::mem::take(&mut self.scratch);
        }
        self.selected = selected;
        Ok(())
    }

    pub(super) fn draw_slot(&self) -> Option<usize> {
        self.selected
            .filter(|_| self.held_ready() && self.paged[0].is_none())
            .map(|i| self.draw_slots[i])
    }
    pub(super) fn sample_parts(&mut self, phase: Option<(usize, f32)>) -> Result<()> {
        let Some(stream) = &mut self.motion else {
            return Ok(());
        };
        stream.poll();
        if let Some(i) = self.selected
            && self.models[i].parts.is_some()
            && let Some(item) = stream.item()
        {
            let sampled = stream
                .sample(&mut self.models[i], phase, self.paged[0].is_some())
                .and_then(|pose| {
                    if let Some(steam) = &mut self.particles {
                        steam.attach_if_needed(item)?;
                    }
                    Ok(pose)
                });
            match sampled {
                Ok(pose) => {
                    self.pose = pose;
                    self.pose_current = true;
                }
                Err(error) => {
                    stream.reject(error);
                    self.pose_current = false;
                    self.pose = Default::default();
                    self.clear_particles()?;
                }
            }
        }
        Ok(())
    }

    /// True if the current selection may be drawn, including an empty hand.
    pub(crate) fn held_ready(&self) -> bool {
        self.selected.is_none_or(|i| {
            self.models[i].parts.is_none() || (self.pose_current && self.held_error().is_none())
        })
    }

    pub(crate) fn held_error(&self) -> Option<&crate::held_parts::Error> {
        self.motion.as_ref()?.error()
    }

    /// CPU/GPU probes only. Poll without advancing hands or emitter clocks.
    /// On success call sample_pose once at the original tick before drawing.
    #[cfg(test)]
    pub(crate) fn poll_held_for_test(&mut self) -> bool {
        let Some(stream) = &mut self.motion else {
            return true;
        };
        stream.poll();
        self.selected
            .is_none_or(|i| self.models[i].parts.is_none() || stream.item().is_some())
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

    pub(super) fn page_poses(
        &self,
        mesh: &CaptureMesh,
        hands: bool,
        vp: glam::Mat4,
    ) -> Result<PagePoses> {
        let mut out = PagePoses::default();
        if let (Some(id), Some(i)) = (self.paged[0], self.selected) {
            // Start the page read in parallel with a cold or pending
            // template. Never advertise a bare socket as a ready pose.
            out.requests[0] = Some(id);
            if self.held_ready() {
                let socket = self.models[i].hand.matrix(mesh)?.0;
                out.poses[0] = Some((id, vp * (socket * self.pose.root)));
            }
        }
        if !hands {
            for (_, slot, socket) in self.visible_stowed() {
                if let Some(id) = self.paged[slot + 1] {
                    out.requests[slot + 1] = Some(id);
                    out.poses[slot + 1] = Some((id, vp * socket.matrix(mesh)?.0));
                }
            }
        }
        Ok(out)
    }
    // Resolve only the two actual sockets for page and portrait draws.
    // Preserve authored order for Inspect's overlapping pick targets.
    fn visible_stowed(&self) -> impl Iterator<Item = (usize, usize, Socket)> {
        let mut pair = std::array::from_fn::<_, 2, _>(|slot| {
            let (_, kind) = self.active.weapons[slot]?;
            let i = self.model_index(kind)?;
            let socket = self.models[i].stow[slot]?;
            self.stowed_visible(i, slot).then_some((i, slot, socket))
        });
        if let [Some(a), Some(b)] = pair
            && a.0 > b.0
        {
            pair.swap(0, 1)
        }
        pair.into_iter().flatten()
    }

    /// Two identical weapons have independent holsters. Only the drawn instance leaves its slot.
    fn stowed_visible(&self, i: usize, slot: usize) -> bool {
        let weapon = self.active.weapons[slot];
        weapon != self.active.held && weapon.is_some_and(|(_, k)| k == self.models[i].kind)
    }
    pub(super) fn holsters(&self, hands: bool) -> impl Iterator<Item = (&Model, Option<Socket>)> {
        self.stowed.iter().map(move |&(i, slot, socket)| {
            let m = &self.models[i];
            let visible = !hands && self.paged[slot + 1].is_none() && self.stowed_visible(i, slot);
            (m, visible.then_some(socket))
        })
    }

    fn hand(&self) -> Option<(&Model, Option<Socket>)> {
        self.selected.filter(|_| self.held_ready()).map(|i| {
            let m = &self.models[i];
            (m, Some(m.hand))
        })
    }

    pub fn sample(&self, mesh: &CaptureMesh, hands: bool, out: &mut Vec<[f32; 3]>) -> Result<()> {
        // The paged draw uses its own immutable mesh. Keep the fixed stream
        // length and clear its entire hand range, including the previous item.
        let hand = self.hand().filter(|_| self.paged[0].is_none());
        for (m, socket) in self.holsters(hands).chain(hand) {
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
        let written = hand.map_or(0, |(model, _)| model.shape.vertices.len());
        out.resize(out.len() + (self.capacity - written), [0.; 3]);
        Ok(())
    }

    pub fn inspect(
        &self,
        mesh: &CaptureMesh,
        display: &mut Vec<(DefinitionId, InspectPart)>,
        hits: &mut Vec<picking::Collider>,
    ) -> Result<()> {
        hits.clear();
        if let Some(anchors) = &self.anchors {
            hits.try_reserve(anchors.len() + 3)?;
            for a in anchors {
                hits.push(a.sample(mesh)?);
            }
        }
        let mut count = 0;
        let hand = self.hand().into_iter().map(|x| (x, 0));
        let stowed = self
            .visible_stowed()
            .map(|(i, slot, s)| ((&self.models[i], Some(s)), slot + 1));
        for ((m, socket), slot) in hand.chain(stowed) {
            let active = slot == 0;
            let Some(socket) = socket else { continue };
            let page = match self.paged[slot] {
                Some(id) => {
                    // The collider must not cover an invisible page.
                    let Some(source) = &self.shapes[slot] else {
                        continue;
                    };
                    Some((id, source))
                }
                None => None,
            };
            let matrix = socket.matrix(mesh)?;
            if let Some(forms) = &m.inspect {
                let (shape, frame) = if active {
                    (forms.hand, matrix.0 * self.pose.root)
                } else {
                    (forms.stowed.ok_or("Missing holster shape")?, matrix.0)
                };
                hits.push(shape.at(frame, picking::Target::Item));
            }
            let (kind, shape, matrix) = if let Some((id, source)) = page {
                (
                    id,
                    source.as_ref(),
                    if active {
                        Forward(matrix.0 * self.pose.root)
                    } else {
                        matrix
                    },
                )
            } else {
                (m.kind, &m.shape, matrix)
            };
            let make_part = || {
                let surface = page
                    .map(|(_, source)| Arc::clone(source))
                    .unwrap_or_else(|| {
                        Arc::new(Attachment {
                            colors: shape.colors.clone(),
                            uv: shape.uv.clone(),
                            indices: shape.indices.clone(),
                            ..Default::default()
                        })
                    });
                (
                    kind,
                    InspectPart {
                        vertices: vec![[0.; 3]; shape.vertices.len()],
                        surface,
                    },
                )
            };
            if display.len() == count {
                display.push(make_part());
            } else if display[count].0 != kind {
                display[count] = make_part();
            }
            for (dst, &v) in display[count].1.vertices.iter_mut().zip(&shape.vertices) {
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

#[test]
fn compact_models_resolve_trusted_sizes_before_the_stream_is_allocated() {
    let mut db: Bank = serde_json::from_value(serde_json::json!({
        "schema":4, "models":[{"kind":8, "action":"equip", "parts":{"guid":"test","actions":[]},
        "hand":{"joint":29,"offset":[0,0,0],"rotation":[0,0,0,1]},"stow":[null,null]}]
    }))
    .unwrap();
    let m = &mut db.models[0];
    assert!(m.uses_bank_mesh(4).unwrap());
    assert!(!m.uses_bank_mesh(3).unwrap());
    m.shape.indices.push(1);
    assert!(m.uses_bank_mesh(4).is_err());
    m.shape.indices.clear();
    m.shape.uv.push([0., 0.]);
    assert!(m.uses_bank_mesh(4).is_err());
    m.shape.uv.clear();
    m.compact = Some([8192, 24_576]);
    assert!(db.fits_budget(0, 8192, 65_536) && db.fits_budget(1, 24_576, 150_000));
    assert!(db.ranges_fit(&[[8192, 24576]]));
    assert!(!db.ranges_fit(&[[8192, 24576]; 257]));
    assert!(!db.ranges_fit(&[[usize::MAX, 0], [1, 0]]));
    db.models[0].compact = Some([8193, 24_579]);
    assert!(!db.fits_budget(0, 8192, 65_536));
    assert!(!db.fits_budget(1, 24_576, 150_000));
}
