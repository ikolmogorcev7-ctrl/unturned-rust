//! Bounded native character inputs. This module owns no Vulkan objects.
//! Source identities, basis conversion and SkinOutput binding joins belong to
//! the caller; an opaque generation is evidence, never authentication here.
#[path = "plan/held.rs"]
mod held;
use glam::{Mat4, Vec3};
use native_engine::rig::Affine;
use std::{fmt, sync::Arc};

pub(crate) const MAX_MESHES: usize = 2;
pub(crate) const MAX_MESH_VERTICES: usize = 50_000;
pub(crate) const MAX_MESH_INDICES: usize = 150_000;
pub(crate) const MAX_VERTICES: usize = 100_000;
pub(crate) const MAX_INDICES: usize = 300_000;
pub(crate) const POSITION_STRIDE: usize = 12;
pub(crate) const INDEX_STRIDE: usize = 4;
pub(crate) const GUARD_BYTES: usize = 64;
pub(crate) const MAX_POSITION_BYTES: usize = 1_200_000;
pub(crate) const MAX_INDEX_BYTES: usize = 1_200_000;
pub(crate) const MAX_LOGICAL_BYTES: usize = 2_400_512;
pub(crate) const MAX_COMPONENT: f32 = 1_000_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CharacterError {
    MeshCount,
    VertexCount { mesh: usize },
    IndexCount { mesh: usize },
    IndexRange { mesh: usize, element: usize },
    Tint { mesh: usize },
    LitMeshCount,
    SurfaceLayer,
    UnexpectedLight,
    MissingLight,
    LightDirection,
    Ambient,
    Overflow,
    Budget,
    Allocation,
    FrameCount,
    PositionCount { mesh: usize },
    PositionDomain { mesh: usize, vertex: usize },
    ModelDomain { mesh: usize },
    Camera(&'static str),
    ViewProjection,
    Mvp { mesh: usize },
    WrongInstallation,
}
impl fmt::Display for CharacterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MeshCount => f.write_str("character mesh count must be1..2"),
            Self::VertexCount { mesh } => {
                write!(f, "character mesh{mesh} vertex count must be3..50000")
            }
            Self::IndexCount { mesh } => write!(
                f,
                "character mesh{mesh} triangle index count must be3..150000"
            ),
            Self::IndexRange { mesh, element } => write!(
                f,
                "character mesh{mesh} index{element} exceeds vertex count"
            ),
            Self::Tint { mesh } => write!(
                f,
                "character mesh{mesh} tint requires finite RGB[0,1] and alpha1"
            ),
            Self::LitMeshCount => f.write_str("lit character surface requires exactly one mesh"),
            Self::SurfaceLayer => {
                f.write_str("character surface layer is outside the installed set")
            }
            Self::UnexpectedLight => f.write_str("character plan does not accept surface light"),
            Self::MissingLight => f.write_str("lit character frame requires surface light"),
            Self::LightDirection => f.write_str("surface light requires a finite unit direction"),
            Self::Ambient => f.write_str("surface ambient must be finite and in [0,1]"),
            Self::Overflow => f.write_str("character count/byte arithmetic overflow"),
            Self::Budget => f.write_str("character aggregate payload/logical budget exceeded"),
            Self::Allocation => f.write_str("character retained CPU allocation failed"),
            Self::FrameCount => {
                f.write_str("character position/model slice count does not match ordered plan")
            }
            Self::PositionCount { mesh } => {
                write!(f, "character mesh{mesh} position count mismatch")
            }
            Self::PositionDomain { mesh, vertex } => write!(
                f,
                "character mesh{mesh} position{vertex} must be finite abs<=1e6"
            ),
            Self::ModelDomain { mesh } => write!(
                f,
                "character mesh{mesh} model must be a native Affine with finite components abs<=1e6"
            ),
            Self::Camera(reason) => write!(f, "character camera: {reason}"),
            Self::ViewProjection => {
                f.write_str("character view-projection must be finite abs<=1e6")
            }
            Self::Mvp { mesh } => write!(f, "character mesh{mesh} MVP is nonfinite"),
            Self::WrongInstallation => {
                f.write_str("character handle is stale, foreign or reinstalled")
            }
        }
    }
}
impl std::error::Error for CharacterError {}

/// A borrowed constructor input. The entire ordered slice is checked first.
pub(crate) struct CharacterMeshInput<'a> {
    pub vertex_count: usize,
    pub indices: &'a [u32],
    pub tint: [f32; 4],
}

/// Immutable retained indices and explicit tint. No mutable getter/Deserialize.
pub(crate) struct CharacterMeshPlan {
    vertex_count: usize,
    indices: Vec<u32>,
    tint: [f32; 4],
}
impl CharacterMeshPlan {
    pub(crate) fn vertex_count(&self) -> usize {
        self.vertex_count
    }
    pub(crate) fn indices(&self) -> &[u32] {
        &self.indices
    }
    pub(crate) fn tint(&self) -> [f32; 4] {
        self.tint
    }
}
impl fmt::Debug for CharacterMeshPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CharacterMeshPlan")
            .field("vertex_count", &self.vertex_count)
            .field("index_count", &self.indices.len())
            .field("tint", &self.tint)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CharacterPlanBytes {
    pub mesh_count: usize,
    pub vertex_count: usize,
    pub index_count: usize,
    pub position_payload_bytes: usize,
    pub index_payload_bytes: usize,
    pub payload_bytes: usize,
    pub guard_bytes: usize,
    pub logical_bytes: usize,
    /// Actual retained index Vec capacities, excluding allocator metadata.
    pub retained_index_bytes: usize,
    pub retained_mesh_metadata_bytes: usize,
}
impl CharacterPlanBytes {
    pub(crate) fn checked_product(count: usize, stride: usize) -> Result<usize, CharacterError> {
        count.checked_mul(stride).ok_or(CharacterError::Overflow)
    }
}

/// Shared with Arc; deliberately no Clone, Deserialize or interior mutability.
pub(crate) struct CharacterPlan {
    content_generation: [u8; 32],
    meshes: Vec<CharacterMeshPlan>,
    bytes: CharacterPlanBytes,
    lit_surface: bool,
    normal_count: usize,
    pub(super) cull_body: bool,
    surface_layers: usize,
    held: Option<held::Selections>,
}
impl CharacterPlan {
    pub(crate) const MAX_SURFACE_LAYERS: usize = 32;
    pub(crate) const MAX_VARIANT_BYTES: usize = 4 * 1024 * 1024;

    /// Called only on a unique plan before sharing it with the GPU owner.
    pub(crate) fn set_surface_layers(&mut self, count: usize) -> Result<(), CharacterError> {
        if self.mesh_count() != 1 || !(1..=Self::MAX_SURFACE_LAYERS).contains(&count) {
            return Err(CharacterError::SurfaceLayer);
        }
        self.surface_layers = count;
        Ok(())
    }

    /// The follow camera can be inside the body. The separate arm mesh
    /// and fixed diagnostic observers retain their two-sided material.
    pub(crate) fn cull_body_back_faces(&mut self) {
        self.cull_body = true;
    }

    pub(super) fn surface_layers(&self) -> usize {
        self.surface_layers
    }

    /// Opt in before sharing the plan. Installation must supply a texture.
    pub(crate) fn new_lit_surface(
        content_generation: [u8; 32],
        inputs: &[CharacterMeshInput<'_>],
    ) -> Result<Self, CharacterError> {
        if inputs.len() != 1 {
            return Err(CharacterError::LitMeshCount);
        }
        let mut plan = Self::new(content_generation, inputs)?;
        plan.lit_surface = true;
        Ok(plan)
    }

    /// Only the skinned prefix uses authored lighting. Rigid attachments use
    /// the zero-filled tail for the lifetime of the installation.
    pub(crate) fn set_normal_count(&mut self, count: usize) -> Result<(), CharacterError> {
        if !self.lit_surface || count > self.meshes[0].vertex_count() {
            return Err(CharacterError::PositionCount { mesh: 0 });
        }
        self.normal_count = count;
        Ok(())
    }

    pub(super) fn lit_surface(&self) -> bool {
        self.lit_surface
    }

    pub(crate) fn new(
        content_generation: [u8; 32],
        inputs: &[CharacterMeshInput<'_>],
    ) -> Result<Self, CharacterError> {
        let mut bytes = Self::preflight(inputs)?;
        // No retained object/vector allocation occurs before full preflight,
        // including every index and the last mesh's tint/counts.
        #[cfg(test)]
        RETAIN_ATTEMPTS.with(|n| n.set(n.get() + 1));
        let mut meshes = Vec::new();
        meshes
            .try_reserve_exact(inputs.len())
            .map_err(|_| CharacterError::Allocation)?;
        for input in inputs {
            let mut indices = Vec::new();
            indices
                .try_reserve_exact(input.indices.len())
                .map_err(|_| CharacterError::Allocation)?;
            indices.extend_from_slice(input.indices);
            bytes.retained_index_bytes = bytes
                .retained_index_bytes
                .checked_add(CharacterPlanBytes::checked_product(
                    indices.capacity(),
                    INDEX_STRIDE,
                )?)
                .ok_or(CharacterError::Overflow)?;
            meshes.push(CharacterMeshPlan {
                vertex_count: input.vertex_count,
                indices,
                tint: input.tint,
            });
        }
        bytes.retained_mesh_metadata_bytes = CharacterPlanBytes::checked_product(
            meshes.capacity(),
            std::mem::size_of::<CharacterMeshPlan>(),
        )?;
        Ok(Self {
            content_generation,
            meshes,
            bytes,
            lit_surface: false,
            normal_count: 0,
            cull_body: false,
            surface_layers: 1,
            held: None,
        })
    }
    fn preflight(inputs: &[CharacterMeshInput<'_>]) -> Result<CharacterPlanBytes, CharacterError> {
        if !(1..=MAX_MESHES).contains(&inputs.len()) {
            return Err(CharacterError::MeshCount);
        }
        let mut b = CharacterPlanBytes {
            mesh_count: inputs.len(),
            ..CharacterPlanBytes::default()
        };
        for (mesh, input) in inputs.iter().enumerate() {
            // Products are checked even for adversarial counts before caps.
            let positions =
                CharacterPlanBytes::checked_product(input.vertex_count, POSITION_STRIDE)?;
            let indices = CharacterPlanBytes::checked_product(input.indices.len(), INDEX_STRIDE)?;
            if !(3..=MAX_MESH_VERTICES).contains(&input.vertex_count) {
                return Err(CharacterError::VertexCount { mesh });
            }
            if !(3..=MAX_MESH_INDICES).contains(&input.indices.len())
                || !input.indices.len().is_multiple_of(3)
            {
                return Err(CharacterError::IndexCount { mesh });
            }
            if input.tint.iter().any(|v| !v.is_finite())
                || input.tint[..3].iter().any(|v| !(0.0..=1.0).contains(v))
                || input.tint[3] != 1.
            {
                return Err(CharacterError::Tint { mesh });
            }
            for (element, &index) in input.indices.iter().enumerate() {
                if index as usize >= input.vertex_count {
                    return Err(CharacterError::IndexRange { mesh, element });
                }
            }
            b.vertex_count = b
                .vertex_count
                .checked_add(input.vertex_count)
                .ok_or(CharacterError::Overflow)?;
            b.index_count = b
                .index_count
                .checked_add(input.indices.len())
                .ok_or(CharacterError::Overflow)?;
            b.position_payload_bytes = b
                .position_payload_bytes
                .checked_add(positions)
                .ok_or(CharacterError::Overflow)?;
            b.index_payload_bytes = b
                .index_payload_bytes
                .checked_add(indices)
                .ok_or(CharacterError::Overflow)?;
        }
        b.payload_bytes = b
            .position_payload_bytes
            .checked_add(b.index_payload_bytes)
            .ok_or(CharacterError::Overflow)?;
        b.guard_bytes = CharacterPlanBytes::checked_product(inputs.len(), 2 * 2 * GUARD_BYTES)?;
        b.logical_bytes = b
            .payload_bytes
            .checked_add(b.guard_bytes)
            .ok_or(CharacterError::Overflow)?;
        if b.vertex_count > MAX_VERTICES
            || b.index_count > MAX_INDICES
            || b.position_payload_bytes > MAX_POSITION_BYTES
            || b.index_payload_bytes > MAX_INDEX_BYTES
            || b.logical_bytes > MAX_LOGICAL_BYTES
        {
            return Err(CharacterError::Budget);
        }
        Ok(b)
    }
    #[allow(
        dead_code,
        reason = "Optional GPU014 entry point awaiting root consumer"
    )]
    pub(crate) fn content_generation(&self) -> &[u8; 32] {
        &self.content_generation
    }
    pub(crate) fn mesh_count(&self) -> usize {
        self.meshes.len()
    }
    pub(crate) fn meshes(&self) -> &[CharacterMeshPlan] {
        &self.meshes
    }
    pub(crate) fn bytes(&self) -> CharacterPlanBytes {
        self.bytes
    }
    #[cfg(test)]
    pub(crate) fn retained_copy_attempts() -> usize {
        RETAIN_ATTEMPTS.with(std::cell::Cell::get)
    }
}
impl fmt::Debug for CharacterPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CharacterPlan")
            .field("mesh_count", &self.meshes.len())
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}
#[cfg(test)]
thread_local! {static RETAIN_ATTEMPTS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}

struct ResourceIdentity;
/// Cloning shares two Arcs. No Vulkan handles/device references are retained.
#[derive(Clone)]
pub(crate) struct CharacterHandle {
    plan: Arc<CharacterPlan>,
    resource: Arc<ResourceIdentity>,
}
impl CharacterHandle {
    /// Backend-only mint after a candidate install succeeds. CPU tests also use
    /// it to check identity rules; a foreign mint cannot match a live GPU owner.
    pub(crate) fn installed(plan: Arc<CharacterPlan>) -> Self {
        Self {
            plan,
            resource: Arc::new(ResourceIdentity),
        }
    }
    pub(crate) fn plan(&self) -> &Arc<CharacterPlan> {
        &self.plan
    }
    pub(crate) fn matches_installation(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.resource, &other.resource) && Arc::ptr_eq(&self.plan, &other.plan)
    }
    pub(crate) fn frame<'a>(
        &'a self,
        instance_revision: u64,
        positions: &'a [&'a [[f32; 3]]],
        renderer_worlds: &'a [Affine],
    ) -> Result<CharacterFrame<'a>, CharacterError> {
        validate_frame_inputs(&self.plan, positions, renderer_worlds)?;
        Ok(CharacterFrame {
            handle: self,
            instance_revision,
            positions,
            renderer_worlds,
            surface_light: None,
            normals: &[],
            surface_layer: 0,
            viewmodel: None,
            particles: &[],
            portrait: &[],
            particle_depth: 0.,
            held: None,
        })
    }
}
impl fmt::Debug for CharacterHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CharacterHandle")
            .field("plan", &self.plan)
            .finish_non_exhaustive()
    }
}

pub(crate) struct CharacterFrame<'a> {
    handle: &'a CharacterHandle,
    instance_revision: u64,
    positions: &'a [&'a [[f32; 3]]],
    renderer_worlds: &'a [Affine],
    surface_light: Option<[f32; 4]>,
    pub(super) normals: &'a [[i8; 4]],
    surface_layer: u32,
    viewmodel: Option<(Mat4, u32)>,
    held: Option<held::Draw>,
    pub(in crate::renderer) particle_depth: f32,
    pub(in crate::renderer) particles: &'a [crate::item_billboards::Quad],
    pub(in crate::renderer) portrait: &'a [crate::item_billboards::Quad],
}
impl<'a> CharacterFrame<'a> {
    pub(crate) fn with_normals(mut self, normals: &'a [[i8; 4]]) -> Result<Self, CharacterError> {
        if normals.len() != self.handle.plan.normal_count {
            return Err(CharacterError::PositionCount { mesh: 0 });
        }
        self.normals = normals;
        Ok(self)
    }

    pub(crate) fn with_particles(
        mut self,
        quads: &'a [crate::item_billboards::Quad],
        depth: f32,
        portrait: &'a [crate::item_billboards::Quad],
    ) -> Self {
        self.portrait = portrait;
        self.particle_depth = depth;
        self.particles = quads;
        self
    }

    /// The subset shares the installed vertex streams and index prefix.
    pub(crate) fn with_viewmodel(mut self, mvp: Mat4, count: u32) -> Result<Self, CharacterError> {
        let meshes = self.handle.plan.meshes();
        if meshes.len() != 1
            || count == 0
            || !count.is_multiple_of(3)
            || count as usize > self.handle.plan.primary_indices(0)
        {
            return Err(CharacterError::IndexCount { mesh: 0 });
        }
        validate_view_projection(&mvp)?;
        self.viewmodel = Some((mvp, count));
        Ok(self)
    }
    pub(crate) fn viewmodel_count(&self) -> Option<u32> {
        self.viewmodel.map(|(_, count)| count)
    }

    pub(crate) fn with_surface_layer(mut self, layer: usize) -> Result<Self, CharacterError> {
        if layer >= self.handle.plan.surface_layers {
            return Err(CharacterError::SurfaceLayer);
        }
        self.surface_layer = layer as u32;
        Ok(self)
    }

    /// The indexed draw's first instance carries the page and a face tile.
    /// Keep the plain surface layer API for all other character draws.
    pub(crate) fn with_outfit_page(
        mut self,
        page: usize,
        [x, y]: [u32; 2],
        face: usize,
    ) -> Result<Self, CharacterError> {
        if self.handle.plan.surface_layers != 4 || page >= 4 || face >= 32 || x > 112 || y > 112 {
            return Err(CharacterError::SurfaceLayer);
        }
        self.surface_layer = (1 << 24) | (y << 14) | (x << 7) | ((face as u32) << 2) | page as u32;
        Ok(self)
    }
    pub(super) fn surface_layer(&self) -> u32 {
        self.surface_layer
    }

    /// Model-space direction toward the source and ambient for this draw only.
    pub(crate) fn with_surface_light(mut self, light: [f32; 4]) -> Result<Self, CharacterError> {
        self.surface_light = Some(light);
        self.validate_surface_light()?;
        Ok(self)
    }

    fn validate_surface_light(&self) -> Result<(), CharacterError> {
        let [x, y, z, ambient] = match (self.handle.plan.lit_surface, self.surface_light) {
            (false, None) => return Ok(()),
            (false, Some(_)) => return Err(CharacterError::UnexpectedLight),
            (true, None) => return Err(CharacterError::MissingLight),
            (true, Some(params)) => params,
        };
        // Allow rounding of the normalized f32 vector, yaw rotation and dot product.
        let squared = Vec3::new(x, y, z).length_squared();
        if !squared.is_finite() || (squared - 1.).abs() > 8. * f32::EPSILON {
            return Err(CharacterError::LightDirection);
        }
        if !(0.0..=1.0).contains(&ambient) {
            return Err(CharacterError::Ambient);
        }
        Ok(())
    }

    /// The shader pair and the last 16 push bytes agree after validate_for.
    pub(super) fn push_tail(&self, mesh: usize) -> [f32; 4] {
        self.surface_light
            .unwrap_or_else(|| self.handle.plan.meshes[mesh].tint())
    }

    #[allow(
        dead_code,
        reason = "Optional GPU014 entry point awaiting root consumer"
    )]
    pub(crate) fn handle(&self) -> &CharacterHandle {
        self.handle
    }
    #[allow(
        dead_code,
        reason = "Optional GPU014 entry point awaiting root consumer"
    )]
    pub(crate) fn instance_revision(&self) -> u64 {
        self.instance_revision
    }
    pub(crate) fn positions(&self) -> &[&[[f32; 3]]] {
        self.positions
    }
    #[allow(
        dead_code,
        reason = "Optional GPU014 entry point awaiting root consumer"
    )]
    pub(crate) fn renderer_worlds(&self) -> &[Affine] {
        self.renderer_worlds
    }
    /// Complete preflight before the caller's FIRST map/write/acquire. The
    /// matrices are recomputed by value after validation, not collected in a Vec.
    pub(crate) fn validate_for(
        &self,
        installed: &CharacterHandle,
        view_projection: &Mat4,
    ) -> Result<(), CharacterError> {
        if !self.handle.matches_installation(installed) {
            return Err(CharacterError::WrongInstallation);
        }
        self.validate_surface_light()?;
        if self.normals.len() != installed.plan.normal_count {
            return Err(CharacterError::PositionCount { mesh: 0 });
        }
        validate_frame_inputs(&installed.plan, self.positions, self.renderer_worlds)?;
        validate_view_projection(view_projection)?;
        for mesh in 0..self.renderer_worlds.len() {
            if !Mat4::from_cols_array(&self.mvp(mesh, *view_projection)).is_finite() {
                return Err(CharacterError::Mvp { mesh });
            }
        }
        Ok(())
    }
    pub(crate) fn mvp(&self, mesh: usize, view_projection: Mat4) -> [f32; 16] {
        if let Some((mvp, _)) = self.viewmodel {
            return mvp.to_cols_array();
        }
        (view_projection * Mat4::from_cols_array(&self.renderer_worlds[mesh].to_cols()))
            .to_cols_array()
    }
}
impl fmt::Debug for CharacterFrame<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CharacterFrame")
            .field("instance_revision", &self.instance_revision)
            .field("mesh_count", &self.positions.len())
            .finish_non_exhaustive()
    }
}
fn validate_frame_inputs(
    plan: &CharacterPlan,
    positions: &[&[[f32; 3]]],
    models: &[Affine],
) -> Result<(), CharacterError> {
    if positions.len() != plan.mesh_count() || models.len() != plan.mesh_count() {
        return Err(CharacterError::FrameCount);
    }
    for (mesh, ((positions, model), layout)) in
        positions.iter().zip(models).zip(plan.meshes()).enumerate()
    {
        if positions.len() != layout.vertex_count() {
            return Err(CharacterError::PositionCount { mesh });
        }
        for (vertex, position) in positions.iter().enumerate() {
            if position
                .iter()
                .any(|v| !v.is_finite() || v.abs() > MAX_COMPONENT)
            {
                return Err(CharacterError::PositionDomain { mesh, vertex });
            }
        }
        if model
            .to_cols()
            .iter()
            .any(|v| !v.is_finite() || v.abs() > MAX_COMPONENT)
        {
            return Err(CharacterError::ModelDomain { mesh });
        }
    }
    Ok(())
}
pub(crate) fn validate_view_projection(view_projection: &Mat4) -> Result<(), CharacterError> {
    if view_projection
        .to_cols_array()
        .iter()
        .any(|v| !v.is_finite() || v.abs() > MAX_COMPONENT)
    {
        Err(CharacterError::ViewProjection)
    } else {
        Ok(())
    }
}
/// Preserve the original observer and material projection.
pub(crate) fn validate_camera(
    eye: Vec3,
    target: Vec3,
    extent: [u32; 2],
) -> Result<Mat4, CharacterError> {
    checked_camera(eye, target, Vec3::Y, extent, 65_f32.to_radians(), 0.05)
}

/// Both player perspectives use the same vertical field of view and depth range.
pub(crate) fn validate_player_camera(
    eye: Vec3,
    target: Vec3,
    up: Vec3,
    extent: [u32; 2],
) -> Result<Mat4, CharacterError> {
    checked_camera(
        eye,
        target,
        up,
        extent,
        super::super::PLAYER_FOV.to_radians(),
        crate::projection::player_near(extent, super::super::PLAYER_FOV)
            .ok_or(CharacterError::Camera("invalid player projection"))?,
    )
}

fn checked_camera(
    eye: Vec3,
    target: Vec3,
    up: Vec3,
    extent: [u32; 2],
    vertical_fov: f32,
    near: f32,
) -> Result<Mat4, CharacterError> {
    if extent.contains(&0) {
        return Err(CharacterError::Camera("zero extent"));
    }
    if !eye.is_finite() || !target.is_finite() {
        return Err(CharacterError::Camera("nonfinite eye/target"));
    }
    let direction = target - eye;
    let length = direction.length_squared();
    if !length.is_finite() || length <= 0. {
        return Err(CharacterError::Camera("degenerate eye/target direction"));
    }
    if !up.is_normalized() {
        return Err(CharacterError::Camera("invalid camera up direction"));
    }
    let side = direction.cross(up).length_squared();
    if !side.is_finite() || side <= 0. {
        return Err(CharacterError::Camera(
            "view direction collinear with camera up",
        ));
    }
    let view_projection = Mat4::perspective_rh(
        vertical_fov,
        extent[0] as f32 / extent[1] as f32,
        near,
        300.,
    ) * Mat4::look_at_rh(eye, target, up);
    validate_view_projection(&view_projection)?;
    Ok(view_projection)
}
