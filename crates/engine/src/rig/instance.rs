//! Atomic native pose and renderer-palette publication. Source admission is separate.
use super::{
    Affine, Pose, PreparedSkin, RigError, Skeleton, SkinBinding, SkinOutput, SkinPalette, buffer,
};
use std::sync::Arc;

pub const MAX_INSTANCE_RENDERERS: usize = 16;

/// One explicit reference frame per renderer, in binding order.
/// Nodes are sampled from the pending pose, including its instance transform.
/// A caller must establish that a node frame is appropriate for its renderer.
#[derive(Clone, Copy, Debug)]
pub enum RendererFrames<'a> {
    Worlds(&'a [Affine]),
    Nodes(&'a [usize]),
}

/// Distinguish a pose/palette failure from a vertex failure in an ordered mesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkinUpdateError {
    Rig(RigError),
    Skin { index: usize, error: RigError },
}

impl std::fmt::Display for SkinUpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rig(error) => write!(f, "instance update: {error}"),
            Self::Skin { index, error } => write!(f, "deformation skin {index}: {error}"),
        }
    }
}

impl std::error::Error for SkinUpdateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Rig(error) | Self::Skin { error, .. } => Some(error),
        }
    }
}

#[derive(Debug)]
struct State {
    pose: Pose,
    palettes: Vec<SkinPalette>,
    renderer_worlds: Vec<Affine>,
}
impl State {
    fn new(skeleton: Arc<Skeleton>, bindings: &[Arc<SkinBinding>]) -> Result<Self, RigError> {
        let mut palettes = Vec::new();
        palettes
            .try_reserve_exact(bindings.len())
            .map_err(|_| RigError::Allocation)?;
        for binding in bindings {
            palettes.push(SkinPalette::new(binding.clone())?);
        }
        Ok(Self {
            pose: Pose::new(skeleton)?,
            palettes,
            renderer_worlds: buffer(bindings.len(), Affine::IDENTITY)?,
        })
    }
}

/// One native instance with a coherent, immutable published frame.
///
/// Bindings retain the supplied order and must share the exact Skeleton Arc.
/// Updates supply native local matrices, instance placement and EACH renderer's
/// actual world frame explicitly. This type does not infer a source/bind pose,
/// renderer frame, source generation, clip sample or geometry selection.
///
/// Two states reuse the existing transactional Pose/SkinPalette buffers. No result
/// vectors are allocated during update. At maximum counts their matrix payload
/// is 4 * (4096 + 16 * 256) * 64 + 2 * 16 * 64 = 2,099,200 bytes;
/// immutable shared topology/bindings, Vec/Arc metadata and allocator costs are extra.
#[derive(Debug)]
pub struct RigInstance {
    published: State,
    pending: State,
    revision: u64,
}
impl RigInstance {
    pub fn new(skeleton: Arc<Skeleton>, bindings: &[Arc<SkinBinding>]) -> Result<Self, RigError> {
        if !(1..=MAX_INSTANCE_RENDERERS).contains(&bindings.len()) {
            return Err(RigError::Limit("instance renderers"));
        }
        // Check the whole association before allocating either mutable state.
        if bindings
            .iter()
            .any(|binding| !Arc::ptr_eq(&skeleton, &binding.skeleton))
        {
            return Err(RigError::DifferentSkeleton);
        }
        Ok(Self {
            published: State::new(skeleton.clone(), bindings)?,
            pending: State::new(skeleton, bindings)?,
            revision: 0,
        })
    }

    pub fn node_count(&self) -> usize {
        self.published.pose.skeleton.node_count()
    }

    pub fn renderer_count(&self) -> usize {
        self.published.palettes.len()
    }

    /// Publish only after the pose and ALL ordered renderer palettes succeed.
    /// Failure preserves every part of the preceding published frame/revision.
    pub fn update(
        &mut self,
        local: &[Affine],
        instance_world: Affine,
        renderer_worlds: &[Affine],
    ) -> Result<(), RigError> {
        let next = self.stage(
            local,
            instance_world,
            RendererFrames::Worlds(renderer_worlds),
        )?;
        self.publish(next);
        Ok(())
    }

    /// Update the rig and all ordered position buffers as one transaction.
    ///
    /// Supply one mesh and one output per renderer, in binding order. A caller
    /// that shares bindings across meshes must maintain their geometry identity.
    /// On error, the previous frame, revision and all visible outputs survive.
    /// Pass an existing pool for chunked vertex work or None for serial execution.
    /// As with update(), locals are absolute for this sample, never deltas.
    pub fn update_skinned(
        &mut self,
        local: &[Affine],
        instance_world: Affine,
        frames: RendererFrames<'_>,
        meshes: &[&PreparedSkin],
        outputs: &mut [SkinOutput],
        pool: Option<&rayon::ThreadPool>,
    ) -> Result<(), SkinUpdateError> {
        if meshes.len() != self.renderer_count() || outputs.len() != meshes.len() {
            return Err(SkinUpdateError::Rig(RigError::CountMismatch));
        }
        let next = self
            .stage(local, instance_world, frames)
            .map_err(SkinUpdateError::Rig)?;
        for (index, ((mesh, output), palette)) in meshes
            .iter()
            .zip(outputs.iter_mut())
            .zip(&self.pending.palettes)
            .enumerate()
        {
            mesh.stage(palette, output, pool)
                .map_err(|error| SkinUpdateError::Skin { index, error })?;
        }

        // All fallible work is complete. These swaps hold exclusive borrows
        // of both the rig and every output and invoke no user code.
        for output in outputs {
            output.publish();
        }
        self.publish(next);
        Ok(())
    }

    fn stage(
        &mut self,
        local: &[Affine],
        instance_world: Affine,
        frames: RendererFrames<'_>,
    ) -> Result<u64, RigError> {
        let frame_count = match frames {
            RendererFrames::Worlds(matrices) => matrices.len(),
            RendererFrames::Nodes(indices) => indices.len(),
        };
        if local.len() != self.node_count() || frame_count != self.renderer_count() {
            return Err(RigError::CountMismatch);
        }
        let next_revision = self
            .revision
            .checked_add(1)
            .ok_or(RigError::Limit("rig instance revisions"))?;
        self.pending.pose.evaluate(local, instance_world)?;
        for (i, palette) in self.pending.palettes.iter_mut().enumerate() {
            let world = match frames {
                RendererFrames::Worlds(matrices) => matrices[i],
                RendererFrames::Nodes(indices) => self.pending.pose.world(indices[i])?,
            };
            palette.update_with_renderer(&self.pending.pose, world)?;
            self.pending.renderer_worlds[i] = world;
        }
        Ok(next_revision)
    }

    fn publish(&mut self, next_revision: u64) {
        std::mem::swap(&mut self.published, &mut self.pending);
        self.revision = next_revision;
    }

    /// Borrowing this view prevents mutation/replacement of the instance while it
    /// is in use. No detached cross-instance/source-generation token is minted.
    pub fn frame(&self) -> Result<RigFrame<'_>, RigError> {
        if self.revision == 0 {
            return Err(RigError::NotEvaluated);
        }
        Ok(RigFrame { instance: self })
    }
}

/// A coherent borrowed pose plus its matching renderer frames/palettes.
#[derive(Debug)]
pub struct RigFrame<'a> {
    instance: &'a RigInstance,
}
impl RigFrame<'_> {
    /// Successful publication count local to this instance, not a global ID,
    /// simulation tick, source hash or persistent reload generation.
    pub fn revision(&self) -> u64 {
        self.instance.revision
    }

    pub fn pose(&self) -> &Pose {
        &self.instance.published.pose
    }

    pub fn renderer_count(&self) -> usize {
        self.instance.renderer_count()
    }

    pub fn renderer(&self, index: usize) -> Result<RigRendererFrame<'_>, RigError> {
        let state = &self.instance.published;
        let palette = state
            .palettes
            .get(index)
            .ok_or(RigError::IndexOutOfBounds)?;
        Ok(RigRendererFrame {
            palette,
            world: state.renderer_worlds[index],
        })
    }
}

/// Palette and placement from the same renderer slot and successful update.
#[derive(Debug)]
pub struct RigRendererFrame<'a> {
    palette: &'a SkinPalette,
    world: Affine,
}
impl RigRendererFrame<'_> {
    pub fn palette(&self) -> &SkinPalette {
        self.palette
    }

    pub fn world(&self) -> Affine {
        self.world
    }
}

#[cfg(test)]
mod tests;
