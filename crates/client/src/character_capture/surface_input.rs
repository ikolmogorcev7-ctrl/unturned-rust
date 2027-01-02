//! CPU preparation of one checked character surface for a later upload.
use native_assets::{
    character_surface::{CharacterSurface, SrgbTopLeftRgba8},
    rig_source::ObjectIdentity,
};
use std::fmt;

const UV0_STRIDE: usize = size_of::<[f32; 2]>();

/// CaptureMesh uses these identity and count types. The position count is
/// supplied separately so this boundary does not borrow an animation frame.
#[derive(Clone, Copy)]
pub(super) struct SelectedMesh<'a> {
    pub(super) generation: [u8; 32],
    pub(super) skin_count: usize,
    pub(super) skin_ordinal: usize,
    pub(super) renderer_identity: &'a ObjectIdentity,
    pub(super) mesh_identity: &'a ObjectIdentity,
    pub(super) vertex_count: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PrepareError {
    Generation,
    SkinCount { expected: usize, received: usize },
    MissingSkin { ordinal: usize },
    RendererIdentity,
    MeshIdentity,
    VertexCount { expected: usize, received: usize },
    ImageKey,
    SizeOverflow,
    Allocation,
}

impl fmt::Display for PrepareError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Generation => out.write_str("surface generation differs from selected mesh"),
            Self::SkinCount { expected, received } => {
                write!(
                    out,
                    "surface has {expected} skins, selection declares {received}"
                )
            }
            Self::MissingSkin { ordinal } => {
                write!(out, "surface has no skin at ordinal {ordinal}")
            }
            Self::RendererIdentity => out.write_str("surface renderer differs from selected mesh"),
            Self::MeshIdentity => out.write_str("surface mesh identity differs from selection"),
            Self::VertexCount { expected, received } => {
                write!(
                    out,
                    "surface has {expected} UV pairs, selection declares {received} vertices"
                )
            }
            Self::ImageKey => {
                out.write_str("selected surface image key differs from the expected key")
            }
            Self::SizeOverflow => out.write_str("selected surface payload size overflow"),
            Self::Allocation => out.write_str("selected surface payload allocation failed"),
        }
    }
}

impl std::error::Error for PrepareError {}

/// Byte counts for retained payload storage, excluding the handle and allocator metadata.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct SurfaceMemory {
    pub(super) uv0_bytes: usize,
    pub(super) pixel_bytes: usize,
    pub(super) payload_bytes: usize,
    pub(super) reserved_bytes: usize,
}

pub(super) struct SurfaceView<'a> {
    pub(super) generation: &'a [u8; 32],
    pub(super) skin_ordinal: usize,
    pub(super) image_key: &'a [u8; 32],
    /// In vertex order, two native-endian f32 components per vertex (8 bytes).
    /// Use as bytes, with no alignment requirement on the slice.
    pub(super) uv0_native_bytes: &'a [u8],
    pub(super) image: SrgbTopLeftRgba8<'a>,
}

/// Owns the UV0 and image bytes of the selected skin in one allocation.
pub(super) struct PreparedSurface {
    generation: [u8; 32],
    skin_ordinal: usize,
    image_key: [u8; 32],
    width: u32,
    height: u32,
    uv0_bytes: usize,
    payload: Vec<u8>,
}

impl PreparedSurface {
    /// The expected image key must come from the selection's descriptor, not
    /// be derived from this surface. A self-consistent older image can have
    /// the correct mesh identities but a different key.
    pub(super) fn prepare(
        surface: &CharacterSurface<'_>,
        selected: SelectedMesh<'_>,
        expected_image_key: [u8; 32],
    ) -> Result<Self, PrepareError> {
        if surface.generation() != &selected.generation {
            return Err(PrepareError::Generation);
        }
        let skin_count = surface.skin_count();
        if skin_count != selected.skin_count {
            return Err(PrepareError::SkinCount {
                expected: skin_count,
                received: selected.skin_count,
            });
        }
        let skin = surface
            .skin(selected.skin_ordinal)
            .ok_or(PrepareError::MissingSkin {
                ordinal: selected.skin_ordinal,
            })?;
        if skin.renderer != selected.renderer_identity {
            return Err(PrepareError::RendererIdentity);
        }
        if skin.mesh != selected.mesh_identity {
            return Err(PrepareError::MeshIdentity);
        }
        if skin.uv.len() != selected.vertex_count {
            return Err(PrepareError::VertexCount {
                expected: skin.uv.len(),
                received: selected.vertex_count,
            });
        }
        if skin.sha256 != &expected_image_key {
            return Err(PrepareError::ImageKey);
        }
        let uv0_bytes = skin
            .uv
            .len()
            .checked_mul(UV0_STRIDE)
            .ok_or(PrepareError::SizeOverflow)?;
        let payload_bytes = uv0_bytes
            .checked_add(skin.image.pixels.len())
            .ok_or(PrepareError::SizeOverflow)?;

        let mut payload = Vec::new();
        #[cfg(test)]
        RESERVE_ATTEMPTS.with(|count| count.set(count.get() + 1));
        payload
            .try_reserve_exact(payload_bytes)
            .map_err(|_| PrepareError::Allocation)?;
        #[cfg(test)]
        let reserved = (payload.as_ptr(), payload.capacity());
        for &[u, v] in skin.uv {
            payload.extend_from_slice(&u.to_ne_bytes());
            payload.extend_from_slice(&v.to_ne_bytes());
        }
        payload.extend_from_slice(skin.image.pixels);
        #[cfg(test)]
        assert_eq!(reserved, (payload.as_ptr(), payload.capacity()));

        Ok(Self {
            generation: selected.generation,
            skin_ordinal: skin.ordinal,
            image_key: *skin.sha256,
            width: skin.image.width,
            height: skin.image.height,
            uv0_bytes,
            payload,
        })
    }

    pub(super) fn view(&self) -> SurfaceView<'_> {
        let (uv0_native_bytes, pixels) = self.payload.split_at(self.uv0_bytes);
        SurfaceView {
            generation: &self.generation,
            skin_ordinal: self.skin_ordinal,
            image_key: &self.image_key,
            uv0_native_bytes,
            image: SrgbTopLeftRgba8 {
                width: self.width,
                height: self.height,
                pixels,
            },
        }
    }

    pub(super) fn memory(&self) -> SurfaceMemory {
        SurfaceMemory {
            uv0_bytes: self.uv0_bytes,
            pixel_bytes: self.payload.len() - self.uv0_bytes,
            payload_bytes: self.payload.len(),
            reserved_bytes: self.payload.capacity(),
        }
    }
}

#[cfg(test)]
thread_local! {
    static RESERVE_ATTEMPTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests;
