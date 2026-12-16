//! Pin texture inputs to one admitted world mesh, then release the CPU copy
//! once its static GPU resources are installed.
mod faces;
use super::{
    CaptureMesh, Result,
    surface_input::{PreparedSurface, SelectedMesh},
};
use crate::{
    character_cpu::{hex, uv_input},
    renderer::{CharacterHandle, CharacterPlan, CharacterSurfaceInput, Renderer},
};
use native_assets::cache::character::PositionOnlyCharacterCache;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};

pub(super) struct SurfaceFiles {
    pub uv: PathBuf,
    pub colour: PathBuf,
    pub file_key: [u8; 32],
    pub image_key: [u8; 32],
}

pub(super) struct PreviewSurface {
    upload: Option<PreparedSurface>,
    faces: Option<faces::FaceBank>,
    report: Value,
}

impl PreviewSurface {
    pub(super) fn prepare(
        files: &SurfaceFiles,
        cache: &PositionOnlyCharacterCache,
        mesh: &CaptureMesh,
    ) -> Result<Self> {
        let selected = SelectedMesh {
            generation: mesh.generation,
            skin_count: mesh.skin_count,
            skin_ordinal: mesh.skin_ordinal,
            renderer_identity: &mesh.renderer_identity,
            mesh_identity: &mesh.mesh_identity,
            vertex_count: mesh.positions()?.len(),
        };
        let upload =
            uv_input::with_surface(cache, &files.uv, &files.colour, files.file_key, |surface| {
                PreparedSurface::prepare(surface, selected, files.image_key)
                    .map_err(|e| e.to_string())
            })?;
        let view = upload.view();
        let memory = upload.memory();
        let report = json!({
            "skin_ordinal":view.skin_ordinal,
            "colour_sha256":hex(&files.file_key), "image_sha256":hex(view.image_key),
            "width":view.image.width, "height":view.image.height,
            "uv_bytes":memory.uv0_bytes,"pixel_bytes":memory.pixel_bytes,
            "upload_payload_bytes":memory.payload_bytes, "upload_reserved_bytes":memory.reserved_bytes,
            "sampling":"nearest_clamp_srgb"
        });
        Ok(Self {
            upload: Some(upload),
            faces: None,
            report,
        })
    }

    pub(super) fn prepare_faces(
        &mut self,
        faces: &[Vec<u8>],
        origin: [u32; 2],
        skin: [u8; 4],
    ) -> Result<()> {
        let upload = self
            .upload
            .as_ref()
            .ok_or("Surface was already installed")?;
        if self.faces.is_some() {
            return Err("Face variants were already prepared".into());
        }
        let bank = faces::FaceBank::prepare(upload.view().image, faces, origin, skin)?;
        let memory = upload.memory();
        let pixels = memory.pixel_bytes * bank.count;
        self.report["face_count"] = json!(bank.count);
        self.report["face_origin"] = json!(origin);
        self.report["base_pixel_bytes"] = json!(memory.pixel_bytes);
        self.report["pixel_bytes"] = json!(pixels);
        self.report["upload_payload_bytes"] = json!(memory.uv0_bytes + pixels);
        self.report["upload_reserved_bytes"] =
            json!(memory.reserved_bytes + bank.pixels.as_ref().map_or(0, Vec::capacity));
        self.faces = Some(bank);
        Ok(())
    }

    pub(super) fn select_face(&mut self, index: usize) -> Result<()> {
        self.faces
            .as_mut()
            .ok_or("Missing character face variants")?
            .select(index)
    }

    pub(super) fn selected_face(&self) -> usize {
        self.faces.as_ref().map_or(0, |bank| bank.selected)
    }

    pub(super) fn into_report(mut self) -> Value {
        if let Some(bank) = self.faces {
            self.report["selected_face"] = json!(bank.selected);
        }
        self.report
    }

    pub(super) fn install(
        &mut self,
        renderer: &mut Renderer,
        mut plan: Arc<CharacterPlan>,
    ) -> Result<CharacterHandle> {
        let upload = self
            .upload
            .as_ref()
            .ok_or("Surface was already installed")?;
        let view = upload.view();
        let pixels = if let Some(bank) = &self.faces {
            Arc::get_mut(&mut plan)
                .ok_or("Character plan was already shared")?
                .set_surface_layers(bank.count)?;
            bank.pixels.as_deref().unwrap_or(view.image.pixels)
        } else {
            view.image.pixels
        };
        let handle = renderer.install_textured_character(
            plan,
            CharacterSurfaceInput {
                generation: *view.generation,
                uv0_native_bytes: view.uv0_native_bytes,
                width: view.image.width,
                height: view.image.height,
                pixels,
            },
        )?;
        self.upload = None;
        if let Some(bank) = &mut self.faces {
            bank.pixels = None;
        }
        Ok(handle)
    }
}
