//! Bounded native skeleton math. Source conversion and clip evaluation are separate.
//! See docs/contracts/NATIVE_RIG_V1.md; no original bind-array layout is inferred.

mod affine;
mod instance;
mod skin;

pub use affine::Affine;
pub use instance::{
    MAX_INSTANCE_RENDERERS, RendererFrames, RigFrame, RigInstance, RigRendererFrame,
    SkinUpdateError,
};
pub use skin::{Influences, PreparedSkin, SkinOutput};
use std::{fmt, sync::Arc};

pub const MAX_RIG_NODES: usize = 4096;
pub const MAX_PALETTE_ENTRIES: usize = 256;
pub const MAX_SKIN_VERTICES: usize = 50_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RigError {
    Limit(&'static str),
    Invalid(&'static str),
    NonFinite(&'static str),
    Singular,
    Allocation,
    CountMismatch,
    IndexOutOfBounds,
    DifferentSkeleton,
    DifferentBinding,
    NotEvaluated,
    VertexFailure(usize),
}
impl fmt::Display for RigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Native rig error: {self:?}")
    }
}
impl std::error::Error for RigError {}

fn buffer<T: Clone>(count: usize, value: T) -> Result<Vec<T>, RigError> {
    let mut output = Vec::new();
    output
        .try_reserve_exact(count)
        .map_err(|_| RigError::Allocation)?;
    output.resize(count, value);
    Ok(output)
}

/// Immutable topology. Node indices are stable; traversal never reorders palette slots.
#[derive(Debug)]
pub struct Skeleton {
    parents: Vec<Option<usize>>,
    order: Vec<usize>,
}
impl Skeleton {
    pub fn new(parents: &[Option<usize>]) -> Result<Arc<Self>, RigError> {
        let count = parents.len();
        if !(1..=MAX_RIG_NODES).contains(&count) {
            return Err(RigError::Limit("skeleton nodes"));
        }
        if parents.iter().flatten().any(|&parent| parent >= count) {
            return Err(RigError::IndexOutOfBounds);
        }
        let mut states = buffer(count, 0_u8)?;
        let mut order = buffer(count, 0_usize)?;
        order.clear();
        let mut stack = buffer(count, 0_usize)?;
        stack.clear();
        // Iterative ancestry walk: each node is entered and completed only once.
        // This supports parent-after-child input and avoids recursive stack growth.
        for start in 0..count {
            let mut cursor = Some(start);
            while let Some(node) = cursor {
                match states[node] {
                    2 => break,
                    1 => return Err(RigError::Invalid("skeleton cycle")),
                    _ => {
                        states[node] = 1;
                        stack.push(node);
                        cursor = parents[node];
                    }
                }
            }
            while let Some(node) = stack.pop() {
                states[node] = 2;
                order.push(node);
            }
        }
        let mut retained = buffer(count, None)?;
        retained.copy_from_slice(parents);
        Ok(Arc::new(Self {
            parents: retained,
            order,
        }))
    }
    pub fn node_count(&self) -> usize {
        self.parents.len()
    }
}

/// Published world matrices plus a reusable transactional evaluation buffer.
#[derive(Debug)]
pub struct Pose {
    skeleton: Arc<Skeleton>,
    world: Vec<Affine>,
    scratch: Vec<Affine>,
    evaluated: bool,
}
impl Pose {
    pub fn new(skeleton: Arc<Skeleton>) -> Result<Self, RigError> {
        let count = skeleton.node_count();
        Ok(Self {
            skeleton,
            world: buffer(count, Affine::IDENTITY)?,
            scratch: buffer(count, Affine::IDENTITY)?,
            evaluated: false,
        })
    }
    pub fn evaluate(&mut self, local: &[Affine], instance_world: Affine) -> Result<(), RigError> {
        if local.len() != self.skeleton.node_count() {
            return Err(RigError::CountMismatch);
        }
        for &node in &self.skeleton.order {
            let parent =
                self.skeleton.parents[node].map_or(instance_world, |parent| self.scratch[parent]);
            self.scratch[node] = parent.compose(local[node])?;
        }
        std::mem::swap(&mut self.world, &mut self.scratch);
        self.evaluated = true;
        Ok(())
    }
    pub fn world(&self, node: usize) -> Result<Affine, RigError> {
        if !self.evaluated {
            return Err(RigError::NotEvaluated);
        }
        self.world
            .get(node)
            .copied()
            .ok_or(RigError::IndexOutOfBounds)
    }
}

/// Ordered bone palette and mesh-relative inverse-bind transforms, never name joins.
#[derive(Debug)]
pub struct SkinBinding {
    skeleton: Arc<Skeleton>,
    renderer_node: usize,
    nodes: Vec<usize>,
    bind_poses: Vec<Affine>,
}
impl SkinBinding {
    pub fn new(
        skeleton: Arc<Skeleton>,
        renderer_node: usize,
        palette_nodes: &[usize],
        bind_poses: &[Affine],
    ) -> Result<Arc<Self>, RigError> {
        let count = palette_nodes.len();
        if !(1..=MAX_PALETTE_ENTRIES).contains(&count) {
            return Err(RigError::Limit("palette entries"));
        }
        if count != bind_poses.len() {
            return Err(RigError::CountMismatch);
        }
        if renderer_node >= skeleton.node_count()
            || palette_nodes
                .iter()
                .any(|&node| node >= skeleton.node_count())
        {
            return Err(RigError::IndexOutOfBounds);
        }
        let mut nodes = buffer(count, 0)?;
        nodes.copy_from_slice(palette_nodes);
        let mut binds = buffer(count, Affine::IDENTITY)?;
        binds.copy_from_slice(bind_poses);
        Ok(Arc::new(Self {
            skeleton,
            renderer_node,
            nodes,
            bind_poses: binds,
        }))
    }
    pub fn palette_len(&self) -> usize {
        self.nodes.len()
    }
}

/// A snapshot in renderer mesh-local space. Failed updates retain the last snapshot.
#[derive(Debug)]
pub struct SkinPalette {
    binding: Arc<SkinBinding>,
    matrices: Vec<Affine>,
    scratch: Vec<Affine>,
    evaluated: bool,
}
impl SkinPalette {
    pub fn new(binding: Arc<SkinBinding>) -> Result<Self, RigError> {
        let count = binding.palette_len();
        Ok(Self {
            binding,
            matrices: buffer(count, Affine::IDENTITY)?,
            scratch: buffer(count, Affine::IDENTITY)?,
            evaluated: false,
        })
    }
    /// Convenience for a native renderer whose frame is exactly the declared node.
    /// Original adapters must prove that frame or pass an explicit renderer matrix.
    pub fn update(&mut self, pose: &Pose) -> Result<(), RigError> {
        self.check_pose(pose)?;
        self.update_with_renderer(pose, pose.world[self.binding.renderer_node])
    }
    /// Explicit renderer frame: do not infer Unity Renderer.localToWorldMatrix
    /// from a Transform when batching or another source feature can alter it.
    pub fn update_with_renderer(
        &mut self,
        pose: &Pose,
        renderer_world: Affine,
    ) -> Result<(), RigError> {
        self.check_pose(pose)?;
        let renderer_inverse = renderer_world.inverse()?;
        for (slot, &node) in self.binding.nodes.iter().enumerate() {
            self.scratch[slot] = renderer_inverse
                .compose(pose.world[node])?
                .compose(self.binding.bind_poses[slot])?;
        }
        std::mem::swap(&mut self.matrices, &mut self.scratch);
        self.evaluated = true;
        Ok(())
    }
    fn check_pose(&self, pose: &Pose) -> Result<(), RigError> {
        if !Arc::ptr_eq(&self.binding.skeleton, &pose.skeleton) {
            return Err(RigError::DifferentSkeleton);
        }
        if !pose.evaluated {
            return Err(RigError::NotEvaluated);
        }
        Ok(())
    }
    pub fn matrices(&self) -> Result<&[Affine], RigError> {
        if !self.evaluated {
            return Err(RigError::NotEvaluated);
        }
        Ok(&self.matrices)
    }
}
