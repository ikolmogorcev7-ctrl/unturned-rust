//! CPU evaluation of an admitted character cache. The definition and
//! both candidate outputs stay private until all ordered skins have succeeded.
pub(super) mod clip;
#[cfg(test)]
mod fixtures;
mod memory;
mod swing;
use swing::Swing;
pub(crate) use swing::SwingSpec;
#[cfg(test)]
mod tests;

use memory::{Budget, Memory, Shape};
use native_assets::{
    cache::character::{MAX_STRING, NodeInput, PositionOnlyCharacterCache, SkinInput},
    rig_source::ObjectIdentity,
};
use native_engine::rig::{
    Affine, Influences, PreparedSkin, RendererFrames, RigError, RigInstance, Skeleton, SkinBinding,
    SkinOutput,
};
use serde::Serialize;
use std::sync::Arc;

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Serialize)]
pub(super) struct NativeReport {
    node_count: usize,
    skin_count: usize,
    skins: Vec<SkinReport>,
    frame_policy: &'static str,
    pose_policy: &'static str,
    local_instance_revision: u64,
    memory: Memory,
}

#[derive(Debug, Serialize)]
struct SkinReport {
    ordinal: usize,
    vertices: usize,
    triangle_indices: usize,
    source_index_count: u32,
    submeshes: usize,
    palette_entries: usize,
    influence_dimension: u8,
    authored_pairs: usize,
    padding_pairs: usize,
    output_positions: usize,
    frame_node: u16,
    renderer_node: u32,
    root_bone_node: u32,
}

/// Owns one successfully deformed mesh and its matching frame. Positions and
/// triangle winding are already native. SkinOutput retains its engine scratch.
#[derive(Debug)]
pub(crate) struct CaptureMesh {
    output: MeshOutput,
    triangles: Vec<u32>,
    pub(crate) generation: [u8; 32],
    pub(crate) skin_ordinal: usize,
    pub(crate) skin_count: usize,
    pub(crate) frame_nodes: [u16; 2],
    pub(crate) renderer_node: u32,
    pub(crate) root_bone_node: u32,
    pub(crate) renderer_identity: ObjectIdentity,
    pub(crate) mesh_identity: ObjectIdentity,
    pub(crate) world: Affine,
}

#[derive(Debug)]
enum MeshOutput {
    Fixed { output: SkinOutput, revision: u64 },
    Moving(Box<Swing>),
    Clip(Box<clip::ClipPlayer>),
    Ground(Box<clip::ground::Player>),
}

impl CaptureMesh {
    pub(crate) fn positions(&self) -> Result<&[[f32; 3]]> {
        let output = match &self.output {
            MeshOutput::Fixed { output, .. } => output,
            MeshOutput::Moving(swing) => &swing.candidate.outputs[self.skin_ordinal],
            MeshOutput::Clip(player) => &player.candidate.outputs[self.skin_ordinal],
            MeshOutput::Ground(player) => &player.candidate.outputs[self.skin_ordinal],
        };
        native(output.positions(), "Character capture positions")
    }

    pub(crate) fn revision(&self) -> Result<u64> {
        match &self.output {
            MeshOutput::Fixed { revision, .. } => Ok(*revision),
            MeshOutput::Clip(player) => {
                Ok(native(player.candidate.instance.frame(), "World pose frame")?.revision())
            }
            MeshOutput::Ground(player) => {
                Ok(native(player.candidate.instance.frame(), "World ground frame")?.revision())
            }
            MeshOutput::Moving(swing) => {
                Ok(native(swing.candidate.instance.frame(), "World pose frame")?.revision())
            }
        }
    }

    pub(crate) fn record_motion(&mut self, moving: bool) {
        if let MeshOutput::Clip(player) = &mut self.output {
            player.record_motion(moving);
        }
    }

    pub(crate) fn record_step_motion(
        &mut self,
        moving: bool,
        sprinting: bool,
        timing: native_engine::motion_audio::FootstepTiming,
    ) {
        if let MeshOutput::Clip(player) = &mut self.output {
            player.record_step_motion(moving, sprinting, timing);
        }
    }

    pub(crate) fn sample_pose(&mut self, ticks: u64, alpha: f32) -> Result<()> {
        match &mut self.output {
            MeshOutput::Fixed { .. } => Ok(()),
            MeshOutput::Moving(swing) => swing.sample(ticks, alpha),
            MeshOutput::Clip(player) => player.sample(ticks, alpha),
            MeshOutput::Ground(_) => Err("Ground preview requires stance weights".into()),
        }
    }

    pub(crate) fn bind_lean(&mut self, node: usize) -> Result<()> {
        let MeshOutput::Ground(player) = &mut self.output else {
            return Err("Missing ground clip set".into());
        };
        player.bind_lean(node)
    }

    pub(crate) fn bind_look(
        &mut self,
        cache: &PositionOnlyCharacterCache,
        joints: crate::look_pose::LookJoints,
    ) -> Result<()> {
        let MeshOutput::Ground(player) = &mut self.output else {
            return Err("Missing ground clip set".into());
        };
        player.bind_look(cache, joints)
    }

    pub(crate) fn set_look(&mut self, look: Option<crate::look_pose::LookState>, radians: f32) {
        if let MeshOutput::Ground(player) = &mut self.output {
            player.lean_radians = radians;
            player.look = look;
        }
    }

    pub(crate) fn sample_ground(
        &mut self,
        ticks: u64,
        alpha: f32,
        weights: impl AsRef<[f32]>,
    ) -> Result<()> {
        let MeshOutput::Ground(player) = &mut self.output else {
            return Err("Missing ground clip set".into());
        };
        player.sample_layered(ticks, alpha, weights.as_ref(), None)
    }

    pub(crate) fn install_overlays(
        &mut self,
        cache: &PositionOnlyCharacterCache,
        files: &[crate::animation_set::OverlayClip],
        masks: &[Vec<bool>],
    ) -> Result<Vec<u32>> {
        let MeshOutput::Ground(player) = &mut self.output else {
            return Err("Gestures require a ground preview".into());
        };
        // The entire set is verified before replacing any installed pose.
        // Debit the byte budget before each read, including legacy JSON.
        let mut remaining = clip::packed::BANK_BYTES;
        let mut bytes = Vec::with_capacity(files.len());
        for g in files {
            let packed = g.file.path.extension().is_some_and(|s| s == "bin");
            let limit = if packed {
                clip::packed::MAX_BYTES
            } else {
                clip::MAX_BYTES
            };
            let data = super::read_input(&g.file.path, &g.id, limit.min(remaining), g.file.sha256)?;
            if data.starts_with(clip::packed::MAGIC) != packed {
                return Err("Overlay encoding does not match manifest".into());
            }
            remaining -= data.len();
            bytes.push(data);
        }
        let data: Vec<_> = bytes.iter().map(Vec::as_slice).collect();
        let selection: Vec<_> = masks.iter().map(Vec::as_slice).collect();
        let fades: Vec<_> = files
            .iter()
            .map(|g| match g.role {
                crate::animation_set::OverlayRole::Gesture(Some(h)) => Some(h.fade_ticks),
                _ => None,
            })
            .collect();
        player.bind_bank(cache, &data, &selection, &fades)
    }

    #[cfg(test)]
    pub(crate) fn sample_gesture(
        &mut self,
        ticks: u64,
        alpha: f32,
        weights: impl AsRef<[f32]>,
        gesture: (usize, u64, f32),
    ) -> Result<()> {
        self.sample_overlay(ticks, alpha, weights, gesture, None)
    }

    pub(crate) fn sample_overlay(
        &mut self,
        ticks: u64,
        alpha: f32,
        weights: impl AsRef<[f32]>,
        gesture: (usize, u64, f32),
        blend: Option<(usize, f32)>,
    ) -> Result<()> {
        let MeshOutput::Ground(player) = &mut self.output else {
            return Err("Gestures require a ground preview".into());
        };
        player.sample_weighted(ticks, alpha, weights.as_ref(), Some(gesture), blend)
    }

    pub(crate) fn pose_policy(&self) -> &'static str {
        match &self.output {
            MeshOutput::Fixed { .. } => "SerializedDescendants",
            MeshOutput::Moving(_) => "DiagnosticLocalSwing",
            MeshOutput::Clip(player) if player.is_paired() => "NativeLocomotion",
            MeshOutput::Clip(_) => "NativeJointClip",
            MeshOutput::Ground(_) => "NativeGroundMotion",
        }
    }

    pub(crate) fn pose_sample(&self) -> Option<serde_json::Value> {
        match &self.output {
            MeshOutput::Fixed { .. } => None,
            MeshOutput::Moving(swing) => Some(swing.report()),
            MeshOutput::Clip(player) => Some(player.report()),
            MeshOutput::Ground(player) => Some(player.report()),
        }
    }

    /// The frame anchor and deformed vertices must use the same renderer space.
    pub(crate) fn joint_in_mesh(&self, node: usize) -> Result<Affine> {
        let MeshOutput::Ground(player) = &self.output else {
            return Err("Viewmodel needs an animated rig".into());
        };
        let frame = native(player.candidate.instance.frame(), "Animated frame")?;
        let world = native(frame.renderer(self.skin_ordinal), "Mesh renderer")?.world();
        let joint = native(frame.pose().world(node), "Viewmodel anchor")?;
        native(
            world.inverse().and_then(|inv| inv.compose(joint)),
            "Joint in renderer",
        )
    }

    /// The actual interpolated overlay phase, also used by attachment_scale.
    pub(crate) fn overlay_phase(&self) -> Option<(usize, f32)> {
        match &self.output {
            MeshOutput::Ground(player) => player.overlay_phase(),
            _ => None,
        }
    }

    pub(crate) fn attachment_scale(&self, node: usize) -> Result<[f32; 3]> {
        match &self.output {
            MeshOutput::Ground(player) => player.attachment_scale(node),
            _ => Ok([1.; 3]),
        }
    }

    pub(crate) fn inspect_anchor(&self) -> Result<Affine> {
        let MeshOutput::Ground(player) = &self.output else {
            return Err("Inspect needs a ground rig".into());
        };
        self.joint_in_mesh(player.spine().ok_or("Inspect needs a declared spine")?)
    }
    pub(crate) fn indices_mut(&mut self) -> &mut [u32] {
        &mut self.triangles
    }

    pub(crate) fn take_indices(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.triangles)
    }
}

fn native<T>(result: std::result::Result<T, RigError>, stage: &str) -> Result<T> {
    result.map_err(|error| format!("{stage}: {error}"))
}

fn ordinal(value: u32) -> Result<usize> {
    usize::try_from(value).map_err(|_| "Character node ordinal overflow".into())
}

fn local(node: &NodeInput) -> Result<Affine> {
    native(
        Affine::from_trs(
            node.translation_bits.map(f32::from_bits),
            node.rotation_bits.map(f32::from_bits),
            node.scale_bits.map(f32::from_bits),
        )
        .and_then(Affine::reflect_z),
        "Character local transform",
    )
}

// Reflect the local translation and orientation once. Authored signed scale
// is applied after inserting native rotation deltas, without decomposing a matrix.
fn unscaled_local(node: &NodeInput) -> Result<Affine> {
    native(
        Affine::from_trs(
            node.translation_bits.map(f32::from_bits),
            node.rotation_bits.map(f32::from_bits),
            [1.; 3],
        )
        .and_then(Affine::reflect_z),
        "Character rest orientation",
    )
}

fn bind(rows: [u32; 16]) -> Result<Affine> {
    native(
        Affine::from_rows(rows.map(f32::from_bits)).and_then(Affine::reflect_z),
        "Character bind transform",
    )
}

fn slot(value: u32) -> Result<u16> {
    u16::try_from(value).map_err(|_| "Character palette slot overflow".into())
}

fn preflight(cache: &PositionOnlyCharacterCache, frames: &[u16]) -> Result<Memory> {
    let data = cache.data();
    if frames.len() != data.skins.len()
        || frames.iter().any(|&v| usize::from(v) >= data.nodes.len())
    {
        return Err("Supply one valid frame node per ordered character skin".into());
    }
    // The immutable cache has already checked source semantics, including zero
    // weight slots, all graph references, topology and the per-skin shape caps.
    let shape = Shape::checked(data)?;
    for node in &data.nodes {
        node.parent.map(ordinal).transpose()?;
        local(node)?;
    }
    for skin in &data.skins {
        ordinal(skin.renderer_node)?;
        for (&node, &rows) in skin.palette_nodes.iter().zip(&skin.bind_rows_bits) {
            ordinal(node)?;
            bind(rows)?;
        }
        for &value in &skin.palette_slots {
            slot(value)?;
        }
    }
    Ok(shape)
}

fn influence(weights: &[u32], slots: &[u32]) -> Result<Influences> {
    let mut result = Influences {
        indices: [0; 4],
        weights: [0.0; 4],
    };
    for (i, (&bits, &value)) in weights.iter().zip(slots).enumerate() {
        result.indices[i] = slot(value)?;
        result.weights[i] = f32::from_bits(bits);
    }
    Ok(result)
}

#[derive(Debug)]
struct NativeMesh {
    prepared: PreparedSkin,
    triangles: Vec<u32>,
}

impl NativeMesh {
    fn new(source: &SkinInput, binding: Arc<SkinBinding>, budget: &mut Budget) -> Result<Self> {
        let mut triangles = budget.reserve(source.triangle_indices.len())?;
        for &[a, b, c] in source.triangle_indices.as_chunks::<3>().0 {
            triangles.extend_from_slice(&[a, c, b]);
        }
        let count = source.positions_bits.len();
        let mut positions = budget.reserve(count)?;
        for bits in &source.positions_bits {
            let [x, y, z] = bits.map(f32::from_bits);
            positions.push([x, y, -z]);
        }
        let dimension = usize::from(source.influence_dimension);
        let mut influences = budget.reserve(count)?;
        for (weights, slots) in source
            .weight_bits
            .chunks_exact(dimension)
            .zip(source.palette_slots.chunks_exact(dimension))
        {
            influences.push(influence(weights, slots)?);
        }
        let prepared = native(
            PreparedSkin::new(binding, &positions, &influences),
            "Character mesh preparation",
        )?;
        Ok(Self {
            prepared,
            triangles,
        })
    }
}

#[derive(Clone, Copy)]
enum Origin {
    Serialized,
    PlayerRoot(u16),
}

#[derive(Debug)]
struct NativeRigDefinition {
    skeleton: Arc<Skeleton>,
    locals: Vec<Affine>,
    bindings: Vec<Arc<SkinBinding>>,
    meshes: Vec<NativeMesh>,
    frame_nodes: [usize; 2],
}

impl NativeRigDefinition {
    fn new(
        cache: &PositionOnlyCharacterCache,
        frames: &[u16],
        origin: Origin,
        budget: &mut Budget,
    ) -> Result<Self> {
        let data = cache.data();
        let mut parents = budget.reserve(data.nodes.len())?;
        let mut locals = budget.reserve(data.nodes.len())?;
        for node in &data.nodes {
            parents.push(node.parent.map(ordinal).transpose()?);
            locals.push(local(node)?);
        }
        if let Origin::PlayerRoot(root) = origin {
            let i = usize::from(root);
            let mut roots = parents
                .iter()
                .enumerate()
                .filter(|(_, parent)| parent.is_none());
            if roots.next().map(|(index, _)| index) != Some(i) || roots.next().is_some() {
                return Err("World preview requires the sole parentless root as anchor".into());
            }
            if data.nodes[i].scale_bits != [1.0_f32.to_bits(); 3] {
                return Err("World preview requires a unit-scale root".into());
            }
            // All palettes share this root. Factor it out before concatenating
            // any f32 translations so a distant origin cannot erase local detail.
            locals[i] = Affine::IDENTITY;
        }
        let skeleton = native(Skeleton::new(&parents), "Character skeleton")?;
        drop(parents);
        let mut bindings = budget.reserve(data.skins.len())?;
        for source in &data.skins {
            let mut nodes = budget.reserve(source.palette_nodes.len())?;
            let mut binds = budget.reserve(source.bind_rows_bits.len())?;
            for (&node, &rows) in source.palette_nodes.iter().zip(&source.bind_rows_bits) {
                nodes.push(ordinal(node)?);
                binds.push(bind(rows)?);
            }
            bindings.push(native(
                SkinBinding::new(
                    skeleton.clone(),
                    ordinal(source.renderer_node)?,
                    &nodes,
                    &binds,
                ),
                "Character skin binding",
            )?);
        }
        // A selected node or any ancestor can move with each new sample.
        // Resolve its world matrix in the same pass as the matching palette.
        let mut frame_nodes = [0; 2];
        for (slot, &node) in frame_nodes.iter_mut().zip(frames) {
            *slot = usize::from(node);
        }
        let mut meshes = budget.reserve(data.skins.len())?;
        for (source, binding) in data.skins.iter().zip(&bindings) {
            meshes.push(NativeMesh::new(source, binding.clone(), budget)?);
        }
        Ok(Self {
            skeleton,
            locals,
            bindings,
            meshes,
            frame_nodes,
        })
    }
}

#[derive(Debug)]
struct Candidate {
    instance: RigInstance,
    outputs: Vec<SkinOutput>,
}

impl Candidate {
    fn new(definition: &NativeRigDefinition, budget: &mut Budget) -> Result<Self> {
        let instance = native(
            RigInstance::new(definition.skeleton.clone(), &definition.bindings),
            "Character instance",
        )?;
        let mut outputs = budget.reserve(definition.meshes.len())?;
        for mesh in &definition.meshes {
            outputs.push(native(
                SkinOutput::new(&mesh.prepared),
                "Character skin output",
            )?);
        }
        Ok(Self { instance, outputs })
    }

    fn deform(&mut self, definition: &NativeRigDefinition) -> Result<()> {
        let meshes: &[&PreparedSkin] = match definition.meshes.as_slice() {
            [one] => &[&one.prepared],
            [one, two] => &[&one.prepared, &two.prepared],
            _ => return Err("Unexpected character skin count".into()),
        };
        self.instance
            .update_skinned(
                &definition.locals,
                Affine::IDENTITY,
                RendererFrames::Nodes(&definition.frame_nodes[..meshes.len()]),
                meshes,
                &mut self.outputs,
                None,
            )
            .map_err(|error| format!("Character {error}"))
    }
}

struct Evaluated {
    definition: NativeRigDefinition,
    candidate: Candidate,
    report: NativeReport,
}

fn evaluate_all(
    cache: &PositionOnlyCharacterCache,
    frame_nodes: &[u16],
    origin: Origin,
) -> Result<Evaluated> {
    let shape = preflight(cache, frame_nodes)?;
    let mut budget = Budget::default();
    let definition = NativeRigDefinition::new(cache, frame_nodes, origin, &mut budget)?;
    let mut candidate = Candidate::new(&definition, &mut budget)?;
    candidate.deform(&definition)?;
    // No output, reference to the candidate or callback escapes on an error.
    let mut skins = budget.reserve(definition.meshes.len())?;
    for (i, source) in cache.data().skins.iter().enumerate() {
        let vertices = definition.meshes[i].prepared.vertex_count();
        skins.push(SkinReport {
            ordinal: i,
            vertices,
            triangle_indices: definition.meshes[i].triangles.len(),
            source_index_count: source.source_index_count,
            submeshes: source.submeshes.len(),
            palette_entries: source.palette_nodes.len(),
            influence_dimension: source.influence_dimension,
            authored_pairs: source.weight_bits.len(),
            padding_pairs: vertices * (4 - usize::from(source.influence_dimension)),
            output_positions: native(
                candidate.outputs[i].positions(),
                "Character deformed positions",
            )?
            .len(),
            frame_node: frame_nodes[i],
            renderer_node: source.renderer_node,
            root_bone_node: source.root_bone_node,
        });
    }
    let report = NativeReport {
        node_count: definition.skeleton.node_count(),
        skin_count: skins.len(),
        skins,
        frame_policy: "CallerSelectedDiagnosticNodeFrame",
        pose_policy: "SerializedDefaultsBeforeRuntime",
        local_instance_revision: native(candidate.instance.frame(), "Character instance frame")?
            .revision(),
        memory: shape.finish(budget)?,
    };
    Ok(Evaluated {
        definition,
        candidate,
        report,
    })
}

pub(super) fn evaluate(
    cache: &PositionOnlyCharacterCache,
    frame_nodes: &[u16],
) -> Result<NativeReport> {
    Ok(evaluate_all(cache, frame_nodes, Origin::Serialized)?.report)
}

// Two copied filenames are the only new allocations in the selected mesh's
// identity metadata. Each has its own cache-string capacity limit.
fn capture_identity(source: &ObjectIdentity) -> Result<ObjectIdentity> {
    let mut serialized_file = String::new();
    serialized_file
        .try_reserve_exact(source.serialized_file.len())
        .map_err(|_| "Character capture identity reservation failed")?;
    if serialized_file.capacity() > MAX_STRING {
        return Err("Character capture identity exceeds metadata budget".into());
    }
    serialized_file.push_str(&source.serialized_file);
    Ok(ObjectIdentity {
        serialized_file,
        path_id: source.path_id,
        class_id: source.class_id,
        object_bytes: source.object_bytes,
        object_sha256: source.object_sha256,
    })
}

enum Motion<'a> {
    Swing(SwingSpec),
    Ground(&'a [Vec<u8>], usize),
    Clip(&'a [u8], Option<&'a [u8]>, Option<&'a [u8]>),
}

pub(super) fn select_for_capture(
    cache: &PositionOnlyCharacterCache,
    frame_nodes: &[u16],
    skin_ordinal: usize,
) -> Result<CaptureMesh> {
    select_mesh(cache, frame_nodes, skin_ordinal, Origin::Serialized, None)
}

pub(super) fn select_for_world(
    cache: &PositionOnlyCharacterCache,
    root: u16,
    skin_ordinal: usize,
    swing: Option<SwingSpec>,
) -> Result<CaptureMesh> {
    select_world_motion(cache, root, skin_ordinal, swing.map(Motion::Swing))
}

pub(super) fn select_for_clip(
    cache: &PositionOnlyCharacterCache,
    root: u16,
    skin_ordinal: usize,
    bytes: &[u8],
    walk: Option<&[u8]>,
) -> Result<CaptureMesh> {
    select_world_motion(
        cache,
        root,
        skin_ordinal,
        Some(Motion::Clip(bytes, walk, None)),
    )
}

pub(super) fn select_for_locomotion(
    cache: &PositionOnlyCharacterCache,
    root: u16,
    skin_ordinal: usize,
    idle: &[u8],
    walk: &[u8],
    run: &[u8],
) -> Result<CaptureMesh> {
    select_world_motion(
        cache,
        root,
        skin_ordinal,
        Some(Motion::Clip(idle, Some(walk), Some(run))),
    )
}

pub(super) fn select_for_ground(
    cache: &PositionOnlyCharacterCache,
    root: u16,
    skin_ordinal: usize,
    clips: &[Vec<u8>],
) -> Result<CaptureMesh> {
    super::check_ground_count(clips.len())?;
    select_cycles(cache, root, skin_ordinal, clips, 0)
}

pub(super) fn select_cycles(
    cache: &PositionOnlyCharacterCache,
    root: u16,
    skin_ordinal: usize,
    clips: &[Vec<u8>],
    initial: usize,
) -> Result<CaptureMesh> {
    select_world_motion(
        cache,
        root,
        skin_ordinal,
        Some(Motion::Ground(clips, initial)),
    )
}

fn select_world_motion(
    cache: &PositionOnlyCharacterCache,
    root: u16,
    skin_ordinal: usize,
    motion: Option<Motion<'_>>,
) -> Result<CaptureMesh> {
    let frames = [root; 2];
    let nodes = frames
        .get(..cache.data().skins.len())
        .ok_or("Too many character skins")?;
    select_mesh(cache, nodes, skin_ordinal, Origin::PlayerRoot(root), motion)
}

fn select_mesh(
    cache: &PositionOnlyCharacterCache,
    frame_nodes: &[u16],
    skin_ordinal: usize,
    origin: Origin,
    motion: Option<Motion<'_>>,
) -> Result<CaptureMesh> {
    let source = cache
        .data()
        .skins
        .get(skin_ordinal)
        .ok_or("Selected character skin ordinal is outside cache")?;
    let mut evaluated = evaluate_all(cache, frame_nodes, origin)?;
    let frame = native(
        evaluated.candidate.instance.frame(),
        "Character capture frame",
    )?;
    let world = native(frame.renderer(skin_ordinal), "Character capture renderer")?.world();
    let revision = frame.revision();
    // Topology belongs to the installed plan. Even the moving path needs
    // neither the input cache nor the CPU index arrays after installation.
    let triangles = std::mem::take(&mut evaluated.definition.meshes[skin_ordinal].triangles);
    let output = if let Some(motion) = motion {
        for mesh in &mut evaluated.definition.meshes {
            mesh.triangles = Vec::new();
        }
        match motion {
            Motion::Ground(clips, initial) => {
                MeshOutput::Ground(Box::new(clip::ground::Player::new(
                    clips,
                    initial,
                    cache,
                    evaluated.definition,
                    evaluated.candidate,
                )?))
            }
            Motion::Swing(spec) => MeshOutput::Moving(Box::new(Swing::new(
                spec,
                cache,
                evaluated.definition,
                evaluated.candidate,
            )?)),
            Motion::Clip(bytes, walk, run) => MeshOutput::Clip(Box::new(clip::ClipPlayer::new(
                bytes,
                walk,
                run,
                cache,
                evaluated.definition,
                evaluated.candidate,
            )?)),
        }
    } else {
        MeshOutput::Fixed {
            output: evaluated.candidate.outputs.swap_remove(skin_ordinal),
            revision,
        }
    };
    Ok(CaptureMesh {
        generation: *cache.generation(),
        skin_ordinal,
        skin_count: evaluated.report.skin_count,
        frame_nodes: {
            let mut selected = [0; 2];
            selected[..frame_nodes.len()].copy_from_slice(frame_nodes);
            selected
        },
        renderer_node: source.renderer_node,
        root_bone_node: source.root_bone_node,
        renderer_identity: capture_identity(&source.renderer)?,
        mesh_identity: capture_identity(&source.mesh)?,
        world,
        output,
        triangles,
    })
}
