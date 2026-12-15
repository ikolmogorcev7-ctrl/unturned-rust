//! Pin texture inputs to one admitted world mesh, then release the CPU copy
//! once its static GPU resources are installed.
use super::{
    CaptureMesh, Result,
    surface_input::{PreparedSurface, SelectedMesh},
};
use crate::{
    Args,
    character_cpu::{hex, uv_input},
    renderer::{CharacterHandle, CharacterPlan, CharacterSurfaceInput, Renderer},
};
use native_assets::cache::character::PositionOnlyCharacterCache;
use serde_json::{Value, json};
use std::sync::Arc;

pub(super) struct PreviewSurface {
    upload: Option<PreparedSurface>,
    pub(super) report: Value,
}

impl PreviewSurface {
    pub(super) fn prepare(
        args: &Args,
        cache: &PositionOnlyCharacterCache,
        mesh: &CaptureMesh,
    ) -> Result<Option<Self>> {
        let Some(uv) = args.character_uv.as_deref() else {
            return Ok(None);
        };
        let colour = args
            .character_colour
            .as_deref()
            .ok_or("World UV requires --character-colour")?;
        let file_key = args
            .character_colour_sha256
            .ok_or("Missing colour SHA-256")?;
        let image_key = args
            .character_image_sha256
            .ok_or("Missing selected image SHA-256")?;
        let selected = SelectedMesh {
            generation: mesh.generation,
            skin_count: mesh.skin_count,
            skin_ordinal: mesh.skin_ordinal,
            renderer_identity: &mesh.renderer_identity,
            mesh_identity: &mesh.mesh_identity,
            vertex_count: mesh.positions()?.len(),
        };
        let upload = uv_input::with_surface(cache, uv, colour, file_key, |surface| {
            PreparedSurface::prepare(surface, selected, image_key).map_err(|e| e.to_string())
        })?;
        let view = upload.view();
        let memory = upload.memory();
        let report = json!({
            "skin_ordinal":view.skin_ordinal,
            "colour_sha256":hex(&file_key), "image_sha256":hex(view.image_key),
            "width":view.image.width, "height":view.image.height,
            "uv_bytes":memory.uv0_bytes,"pixel_bytes":memory.pixel_bytes,
            "upload_payload_bytes":memory.payload_bytes, "upload_reserved_bytes":memory.reserved_bytes,
            "sampling":"nearest_clamp_srgb"
        });
        Ok(Some(Self {
            upload: Some(upload),
            report,
        }))
    }

    pub(super) fn install(
        &mut self,
        renderer: &mut Renderer,
        plan: Arc<CharacterPlan>,
    ) -> Result<CharacterHandle> {
        let upload = self
            .upload
            .as_ref()
            .ok_or("Surface was already installed")?;
        let view = upload.view();
        let handle = renderer.install_textured_character(
            plan,
            CharacterSurfaceInput {
                generation: *view.generation,
                uv0_native_bytes: view.uv0_native_bytes,
                width: view.image.width,
                height: view.image.height,
                pixels: view.image.pixels,
            },
        )?;
        self.upload = None;
        Ok(handle)
    }
}
