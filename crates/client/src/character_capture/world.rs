//! Fixed or player-following views for live previews and bounded captures. The controller, eye
//! queries and audio listener keep using the normal first-person simulation.
#[cfg(test)]
mod action_probe;
#[cfg(test)]
mod contact_probe;
mod gestures;
#[cfg(test)]
mod held_probe;
mod motion;
use gestures::PoseControls;
mod inputs;
use super::{
    Result, TINT, artifact::StagedPng, build_outfitted_plan, image, outfit, window::check_extent,
};
use crate::camera::{
    lean::Side,
    third::{Follow, Frame, View},
};
use crate::ground_motion::{GroundBlend, GroundMotion};
use crate::{
    Args, SceneGeometry,
    character_cpu::{self, CaptureMesh},
    renderer::{CharacterHandle, DrawOutcome, Renderer},
};
use glam::{Quat, Vec3};
use native_engine::rig::Affine;
use serde_json::{Value, json};
use std::str::FromStr;
use winit::keyboard::KeyCode;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Observer {
    eye: Vec3,
    target: Vec3,
}

impl FromStr for Observer {
    type Err = &'static str;

    fn from_str(raw: &str) -> std::result::Result<Self, Self::Err> {
        const INVALID: &str = "Expected six finite observer coordinates in -100000..100000";
        let mut tokens = raw.split(',');
        let mut values = [0_f32; 6];
        for value in &mut values {
            *value = tokens.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
            if !value.is_finite() || value.abs() > 100_000.0 {
                return Err(INVALID);
            }
        }
        if tokens.next().is_some() {
            return Err(INVALID);
        }
        let [x, y, z, tx, ty, tz] = values;
        let eye = Vec3::new(x, y, z);
        let target = Vec3::new(tx, ty, tz);
        let direction = (target - eye).normalize_or_zero();
        if direction.cross(Vec3::Y).length_squared() < 1e-6 {
            return Err("Observer needs a nonvertical viewing direction");
        }
        Ok(Self { eye, target })
    }
}

fn placement(feet: Vec3, yaw: f32) -> Result<Affine> {
    // At positive yaw, the controller turns its forward -Z toward +X.
    Ok(Affine::from_trs(
        feet.to_array(),
        Quat::from_rotation_y(-yaw).to_array(),
        [1.; 3],
    )?)
}

struct Capture {
    file: StagedPng,
    limit: u64,
}

type FirstTrack = GroundBlend<{ crate::animation_set::MAX_CYCLES }>;

/// Only the compatibility adapter knows the two complete schema-1 layouts.
enum Cycles {
    Configured(crate::animation_set::Controller),
    Ground(GroundBlend<{ GroundMotion::ALL.len() }>),
    WithClimb(GroundBlend<{ GroundMotion::WITH_CLIMB.len() }>),
}

impl Cycles {
    fn new(count: usize) -> Result<Self> {
        if count == GroundMotion::ALL.len() {
            Ok(Self::Ground(GroundBlend::new(GroundMotion::IdleStand)))
        } else if count == GroundMotion::WITH_CLIMB.len() {
            Ok(Self::WithClimb(GroundBlend::new(GroundMotion::IdleStand)))
        } else {
            Err("Unsupported character cycle layout".into())
        }
    }

    fn record(&mut self, state: &native_engine::player::MotionState) {
        match self {
            Self::Configured(controller) => controller.record(state),
            Self::Ground(b) => {
                b.record(state);
            }
            Self::WithClimb(b) => {
                b.record(state);
            }
        };
    }

    fn names(&self) -> Value {
        match self {
            Self::Ground(_) => json!(GroundMotion::ALL.map(GroundMotion::clip_name)),
            Self::WithClimb(_) => json!(GroundMotion::WITH_CLIMB.map(GroundMotion::clip_name)),
            Self::Configured(controller) => json!(controller.names()),
        }
    }

    fn sample(
        &self,
        mesh: &mut CaptureMesh,
        layer: Option<&PoseControls>,
        hands: Option<&FirstTrack>,
        ticks: u64,
        alpha: f32,
    ) -> Result<()> {
        let apply = |mesh: &mut CaptureMesh, weights: &[f32]| -> Result<()> {
            if let Some(layer) = layer {
                layer.sample(mesh, ticks, alpha, weights, hands.is_some())?;
            } else {
                mesh.sample_ground(ticks, alpha, weights)?;
            }
            Ok(())
        };
        match self {
            Self::Configured(controller) => {
                let weights = match hands {
                    Some(track) => track.sample(alpha),
                    None => controller.sample(alpha),
                }
                .ok_or("Invalid pose fraction")?;
                apply(mesh, &weights[..controller.names().len()])
            }
            Self::Ground(b) => apply(
                mesh,
                &b.sample(alpha).ok_or("Invalid ground pose fraction")?,
            ),
            Self::WithClimb(b) => apply(
                mesh,
                &b.sample(alpha).ok_or("Invalid ground pose fraction")?,
            ),
        }
    }
}

pub(crate) struct Preview {
    mesh: CaptureMesh,
    outfit: Option<outfit::Outfit>,
    initial_hints: [Option<u16>; 2],
    viewmodel: Option<crate::viewmodel::Viewmodel>,
    viewmodel_frames: u64,
    first_track: Option<FirstTrack>,
    ground: Option<Cycles>,
    controls: Option<PoseControls>,
    preview_sha256: Option<[u8; 32]>,
    surface: Option<super::surface::PreviewSurface>,
    observer: Observer,
    follow: Option<Follow>,
    lean_blocked: bool,
    look: Option<crate::look_pose::LookState>,
    view: Option<View>,
    last_script: Option<u64>,
    hidden_attempts: u64,
    hidden_frames: u64,
    constrained_frames: u64,
    light: Option<super::SurfaceLight>,
    capture: Option<Capture>,
    handle: Option<CharacterHandle>,
    attempts: u64,
    last: Option<(Vec3, f32, [u32; 2])>,
}

/// Small standing pose captured before ownership of UVs and indices passes to Vulkan.
pub(crate) struct InspectMesh {
    pub normals: Vec<[i8; 4]>,
    pub positions: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub spine: Affine,
    pub equipment: Vec<(u16, super::equipment::InspectPart)>,
    pub hits: Vec<super::equipment::picking::Collider>,
    pub steam: Option<crate::renderer::inspect::InspectSource>,
}
impl Preview {
    /// Animation template IDs, independent of the page and the item instance.
    /// Calling this never selects, restarts or samples an animation.
    pub(crate) fn prefetch_held(&mut self, hints: [Option<u16>; 2]) {
        self.initial_hints = hints;
        if let Some(o) = &mut self.outfit {
            o.gear.prefetch(hints);
        }
    }

    pub(crate) fn prepare_outfit(
        &mut self,
        source: outfit::Clothing<'_>,
        bank: Option<super::equipment::Bank>,
        profile: &std::path::Path,
    ) -> Result<Option<super::equipment::InspectParts>> {
        let mut gear = super::equipment::Gear::default();
        if let Some(bank) = bank {
            bank.validate(&self.mesh)?;
            let controls = self
                .controls
                .as_ref()
                .ok_or("Equipment requires animations")?;
            for m in &bank.models {
                controls.action_slot(&m.action)?;
                if let Some(pair) = &m.sprint {
                    for id in pair {
                        controls.action_slot(id)?;
                    }
                }
            }
            gear.install_with_hints(
                bank,
                profile,
                |id| {
                    let index = controls.action_slot(id)?;
                    Ok((index, controls.layer.duration(index)))
                },
                self.initial_hints,
            )?;
        }
        let inspect = super::equipment::InspectParts::prepare(&gear)?;
        self.outfit = Some(
            self.surface
                .as_mut()
                .ok_or("Missing clothing surface")?
                .outfit(source, gear)?,
        );
        // Hints were consumed by the new generation. The warm entries are
        // reusable, without pinning a startup prediction indefinitely.
        self.prefetch_held([None; 2]);
        Ok(inspect)
    }
    pub(crate) fn action_duration(&self, action: &str) -> Result<u32> {
        let control = self
            .controls
            .as_ref()
            .ok_or("Use requires equipment controls")?;
        Ok(control.layer.duration(control.action_slot(action)?))
    }
    pub(crate) fn validate_use(&self, action: &str, duration: u32) -> Result<()> {
        if self.action_duration(action)? != duration {
            return Err("Use duration does not match clip".into());
        }
        Ok(())
    }
    pub(crate) fn resume_pose(
        &mut self,
        gesture: Option<usize>,
        draw_age: Option<u32>,
        release_age: Option<u32>,
        using: Option<(&str, u32)>,
    ) -> Result<()> {
        if let Some(control) = &mut self.controls {
            let action = match using {
                Some((name, age)) => Some((control.action_slot(name)?, age)),
                None => None,
            };
            control
                .layer
                .resume(gesture, draw_age, release_age, action)?;
        }
        Ok(())
    }

    pub(crate) fn cancel_release(&mut self) {
        if let Some(control) = &mut self.controls {
            control.layer.cancel_release();
        }
    }

    pub(crate) fn release_held(&mut self, tick: u64) {
        if let Some(control) = &mut self.controls {
            control.layer.releasing(tick);
        }
    }
    #[cfg(test)]
    pub(crate) fn equip_duration(&self) -> Option<u32> {
        self.controls.as_ref()?.layer.held_duration()
    }
    #[cfg(test)]
    pub(crate) fn held_pose(&self, tick: u64) -> [(usize, u64); 2] {
        let layer = &self.controls.as_ref().unwrap().layer;
        [false, true].map(|first| {
            let time = layer.sample(tick, 1., first).unwrap().unwrap();
            (time.id, time.ticks)
        })
    }

    pub(crate) fn use_held(&mut self, action: &str, tick: u64) -> Result<bool> {
        let Some(control) = &mut self.controls else {
            return Ok(false);
        };
        let slot = control.action_slot(action)?;
        Ok(control.layer.use_held(slot, tick))
    }
    #[cfg(test)]
    pub(crate) fn check_restored_outfit(
        &self,
        clothes: outfit::Equipped,
        weapons: [Option<(u32, u16)>; 2],
        pages: [Option<u16>; 3],
    ) {
        let o = self.outfit.as_ref().unwrap();
        assert_eq!(o.active, clothes);
        assert_eq!(o.gear.active.weapons, weapons);
        assert_eq!(o.gear.paged, pages);
    }

    #[cfg(test)]
    pub(crate) fn page_probe(
        &mut self,
        shapes: &[Option<std::sync::Arc<outfit::Attachment>>; 3],
        hands: bool,
    ) -> (bool, Option<glam::Mat4>) {
        let o = self.outfit.as_mut().unwrap();
        o.gear.shapes.clone_from(shapes);
        let poses = o
            .gear
            .page_poses(&self.mesh, hands, glam::Mat4::IDENTITY)
            .unwrap();
        assert_eq!(poses.requests[0], o.gear.paged[0]);
        if hands {
            assert_eq!(poses.requests[1..], [None, None]);
        }
        let ready = o.gear.held_ready();
        assert_eq!(
            poses.poses[0].map(|(id, _)| id),
            poses.requests[0].filter(|_| ready)
        );
        let _ = o.pose(&self.mesh, hands).unwrap();
        assert!(o.gear.held_error().is_none());
        (o.gear.held_ready(), poses.poses[0].map(|(_, m)| m))
    }
    pub(crate) fn page_ids(&mut self, ids: [Option<u16>; 3]) {
        if let Some(o) = &mut self.outfit {
            o.gear.paged = ids;
        }
    }
    /// Page I/O and template loading can finish between two draws of the same tick.
    pub(crate) fn inspect_availability(&self) -> (bool, [Option<u16>; 3]) {
        let Some(o) = &self.outfit else {
            return (true, [None; 3]);
        };
        let gear = &o.gear;
        (
            gear.held_ready(),
            std::array::from_fn(|i| gear.shapes[i].as_ref().and(gear.paged[i])),
        )
    }

    pub(crate) fn page_assets(&mut self, r: &crate::renderer::Renderer) {
        if let Some(o) = &mut self.outfit
            && (o.gear.paged.iter().any(Option::is_some)
                || o.gear.shapes.iter().any(Option::is_some))
        {
            o.gear.shapes = o.gear.paged.map(|id| id.and_then(|k| r.page_shape(k)));
        }
    }
    pub(crate) fn set_loadout(
        &mut self,
        loadout: super::equipment::Loadout,
        tick: u64,
        restart: bool,
    ) -> Result<bool> {
        let Some(o) = &mut self.outfit else {
            return Ok(true);
        };
        o.gear.paged = [None; 3];
        o.gear.shapes = Default::default();
        o.gear.active.weapons = loadout.weapons;
        if o.gear.active.held == loadout.held && !restart {
            return Ok(true);
        }
        let selected = loadout.held.and_then(|(_, k)| o.gear.model_index(k));
        if let Some(control) = &mut self.controls {
            if let Some(i) = selected {
                let model = &o.gear.models[i];
                let sprint = match &model.sprint {
                    Some([a, b]) => Some([control.action_slot(a)?, control.action_slot(b)?]),
                    None => None,
                };
                let slot = control.action_slot(&model.action)?;
                control
                    .layer
                    .equip(Some(slot), tick, model.hand.joint, sprint)?;
            } else {
                control.layer.equip(None, tick, 0, None)?;
            }
        }
        o.gear.select_particles(loadout.held)?;
        o.gear.select(selected)?;
        o.gear.active.held = loadout.held;
        Ok(true)
    }
    pub(crate) fn equip(&mut self, active: outfit::Equipped) {
        if let Some(o) = &mut self.outfit {
            o.active = active;
        }
    }
    pub(crate) fn inspect_pose(
        &self,
        body: &mut InspectMesh,
        parts: &mut std::collections::BTreeMap<String, outfit::Attachment>,
    ) -> Result<()> {
        let Some(o) = &self.outfit else { return Ok(()) };
        if o.gear.models.is_empty() {
            return Ok(());
        }
        body.steam = o.gear.inspect_source();
        body.positions.copy_from_slice(self.mesh.positions()?);
        body.normals.copy_from_slice(self.mesh.normals());
        body.spine = self.mesh.inspect_anchor()?;
        for (name, src) in ["vest", "pack"].into_iter().zip(&o.parts) {
            let dst = parts.get_mut(name).ok_or("Missing inspection attachment")?;
            for (point, &v) in dst.vertices.iter_mut().zip(src) {
                *point = outfit::place(body.spine, v)?;
            }
        }
        o.gear
            .inspect(&self.mesh, &mut body.equipment, &mut body.hits)
    }

    pub(crate) fn inspect_mesh(&mut self) -> Result<InspectMesh> {
        self.sample_pose(0, 1.)?;
        let size = self.mesh.positions()?.len();
        if size > 4096 || self.mesh.indices_mut().len() > 12288 {
            return Err("Inspect mesh exceeds the overlay budget".into());
        }
        let uv = self
            .surface
            .as_ref()
            .ok_or("Inspect needs a surface")?
            .inspect_uv()?;
        if uv.len() != size {
            return Err("Inspect requires matching UVs".into());
        }
        Ok(InspectMesh {
            normals: self.mesh.normals().to_vec(),
            positions: self.mesh.positions()?.to_vec(),
            uv,
            indices: self.mesh.indices_mut().to_vec(),
            spine: self.mesh.inspect_anchor()?,
            equipment: Vec::new(),
            hits: Vec::new(),
            steam: None,
        })
    }
    pub(crate) fn check_window(window: &winit::window::Window) -> Result<()> {
        if window.is_minimized() == Some(true) {
            return Err("Cannot present a minimized world preview".into());
        }
        let size = window.inner_size();
        check_extent([size.width, size.height])
    }

    pub(crate) fn prepare(args: &Args) -> Result<Option<Self>> {
        if args.character_world_cache.is_none() && args.character_preview.is_none() {
            return Ok(None);
        }
        if !args.character_live {
            let limit = args.frames.ok_or("Missing frame count")?;
            if limit > 60_000 {
                return Err("World preview is limited to 60000 presented frames".into());
            }
            check_extent([args.width, args.height])?;
        }
        let inputs = inputs::Inputs::resolve(args)?;
        if args.character_step_sync && inputs.walk.is_none() {
            return Err("Step sync requires a preview with idle and walk loops".into());
        }
        let cache = character_cpu::load(&inputs.positions, Some(inputs.generation))?;
        let mut ground = inputs
            .ground
            .as_ref()
            .map(|clips| Cycles::new(clips.len()))
            .transpose()?;
        let mut overlays = Vec::new();
        let mut mesh = if let Some(set) = inputs.catalog {
            let mesh = character_cpu::prepare_set(&cache, inputs.root, inputs.ordinal, &set)?;
            ground = Some(Cycles::Configured(set.controller));
            overlays = set.overlays;
            mesh
        } else if let Some(clips) = &inputs.ground {
            character_cpu::prepare_ground(&cache, inputs.root, inputs.ordinal, clips)?
        } else {
            character_cpu::prepare_world(
                &cache,
                inputs.root,
                inputs.ordinal,
                args.character_pose_swing,
                inputs.idle.as_ref(),
                inputs.walk.as_ref(),
                inputs.run.as_ref(),
            )?
        };
        if let Some((files, roots)) = inputs.gestures {
            overlays = gestures::legacy(files, roots).into();
        }
        let mut controls = if !overlays.is_empty() {
            Some(PoseControls::prepare(
                &cache,
                &mut mesh,
                &overlays,
                args.gesture_smoke.as_deref(),
                &args.action_key,
            )?)
        } else if args.gesture_smoke.is_some() || !args.action_key.is_empty() {
            return Err("Requested an animation without any overlay clips".into());
        } else {
            None
        };
        if let Some(id) = &args.action_smoke {
            controls
                .as_mut()
                .ok_or("Action requires an animation set")?
                .play_action(id, 0)?;
        }
        let surface = inputs
            .surface
            .as_ref()
            .map(|files| super::surface::PreviewSurface::prepare(files, &cache, &mesh))
            .transpose()?;
        let viewmodel = inputs
            .viewmodel
            .map(|(path, key)| crate::viewmodel::Viewmodel::load(&path, key, &mut mesh))
            .transpose()?;
        let first_track = match (&viewmodel, &ground) {
            (Some(_), Some(Cycles::Configured(controller))) => {
                Some(controller.first_person_track())
            }
            (Some(_), _) => return Err("Viewmodel requires a configured animation set".into()),
            _ => None,
        };
        let follow = args.player_view.map(Follow::new);
        let observer = match (args.character_observer, &follow) {
            (Some(fixed), None) => fixed,
            // Only used after update_camera provides the actual view.
            (None, Some(_)) => Observer {
                eye: Vec3::ZERO,
                target: Vec3::NEG_Z,
            },
            _ => return Err("Expected one world camera".into()),
        };
        let capture = if args.character_live {
            None
        } else {
            Some(Capture {
                file: StagedPng::new(args.character_png.as_deref().ok_or("Missing PNG name")?)?,
                limit: args.frames.ok_or("Missing frame count")?,
            })
        };
        Ok(Some(Self {
            mesh,
            outfit: None,
            initial_hints: [None; 2],
            viewmodel,
            viewmodel_frames: 0,
            first_track,
            ground,
            controls,
            preview_sha256: inputs.preview_sha256,
            surface,
            observer,
            follow,
            lean_blocked: false,
            look: None,
            view: None,
            last_script: None,
            hidden_attempts: 0,
            hidden_frames: 0,
            constrained_frames: 0,
            light: args.character_light,
            capture,
            handle: None,
            attempts: 0,
            last: None,
        }))
    }

    /// Optional profile input, admitted once before GPU installation.
    pub(crate) fn prepare_faces(
        &mut self,
        faces: &[Vec<u8>],
        origin: [u32; 2],
        skin: [u8; 4],
    ) -> Result<()> {
        self.surface
            .as_mut()
            .ok_or("Face variants require a character surface")?
            .prepare_faces(faces, origin, skin)
    }

    pub(crate) fn face_index(&self) -> usize {
        self.surface.as_ref().map_or(0, |s| s.selected_face())
    }

    pub(crate) fn select_face(&mut self, index: usize) -> Result<()> {
        self.surface
            .as_mut()
            .ok_or("Missing character surface")?
            .select_face(index)
    }

    pub(crate) fn particle_bank(&self) -> Option<&crate::item_particles::ParticleBank> {
        self.outfit.as_ref().and_then(|o| o.gear.particle_bank())
    }

    pub(crate) fn install(&mut self, renderer: &mut Renderer) -> Result<()> {
        if self.capture.is_some() {
            check_extent(renderer.dimensions())?;
        }
        let (mut plan, _) =
            build_outfitted_plan(&mut self.mesh, self.light.is_some(), self.outfit.as_mut())?;
        if self.follow.is_some() {
            std::sync::Arc::get_mut(&mut plan)
                .ok_or("Expected a unique character plan before installation")?
                .cull_body_back_faces();
        }
        self.handle = Some(match &mut self.surface {
            Some(surface) => surface.install(
                renderer,
                plan,
                self.outfit.as_mut().and_then(|o| o.upload.take()),
            )?,
            None => renderer.install_character(plan)?,
        });
        renderer.install_particles(self.particle_bank())?;
        Ok(())
    }

    pub(crate) fn press(&mut self, code: KeyCode, ticks: u64) -> Result<()> {
        if code == KeyCode::KeyH
            && let Some(camera) = &mut self.follow
        {
            camera.press(code);
        }
        if let Some(layer) = &mut self.controls {
            layer.press(code, ticks)?;
        }
        Ok(())
    }

    /// Only dispatch the cosmetic action after a successful transaction.
    pub(crate) fn pickup_gesture(&mut self, ticks: u64) -> Result<()> {
        if let Some(layer) = &mut self.controls
            && layer.action_slot("pickup").is_ok()
        {
            layer.play_action("pickup", ticks)?;
        }
        Ok(())
    }

    pub(crate) fn restore_follow(
        &mut self,
        camera: Follow,
    ) -> std::result::Result<(), &'static str> {
        *self.follow.as_mut().ok_or("Missing follow camera")? = camera;
        Ok(())
    }

    pub(crate) fn select_shoulder(&mut self, side: Side) {
        if let Some(camera) = &mut self.follow {
            camera.choose_side(side);
        }
    }

    pub(crate) fn reset_life_pose(&mut self) {
        if let Some(controls) = &mut self.controls {
            controls.layer.reset_life();
        }
    }

    pub(crate) fn clear_pose_action(&mut self) {
        if let Some(controls) = &mut self.controls {
            controls.layer.reset();
        }
    }

    pub(crate) fn take_gesture_controller(&mut self) -> Option<crate::held_actions::HeldActions> {
        self.controls.as_mut()?.layer.held.take()
    }

    pub(crate) fn present_gesture(
        &mut self,
        event: native_engine::simulation::GestureEvent,
        looping: bool,
        tick: u64,
    ) -> Result<()> {
        if let Some(g) = &mut self.controls {
            g.layer.observe(event, looping, tick)?;
        }
        Ok(())
    }

    pub(crate) fn resolve_pose(
        &mut self,
        motion: &native_engine::player::MotionState,
        ticks: u64,
        wish: [f32; 2],
        yaw: f32,
    ) -> Result<()> {
        self.lean_blocked = motion.mode == native_engine::player::MotionMode::Climb
            || (motion.sprinting && motion.requested_moving);
        let (hand_motion, hand_wish) = if let Some(g) = &mut self.controls {
            let input = g.layer.hand_motion(*motion, wish, ticks);
            g.layer.resolve(&input.0, ticks)?;
            input
        } else {
            (*motion, wish)
        };
        if let Some(vm) = &mut self.viewmodel {
            vm.set_climbing(motion.mode == native_engine::player::MotionMode::Climb);
            vm.record_sway(&hand_motion, hand_wish, yaw);
        }
        if let (Some(Cycles::Configured(controller)), Some(track)) =
            (&self.ground, &mut self.first_track)
        {
            let base = self
                .controls
                .as_ref()
                .map(|g| g.layer.hand_base(ticks))
                .transpose()?
                .unwrap_or_default();
            controller.record_first_person(track, motion, base);
        }
        Ok(())
    }

    pub(crate) fn gesture_ids(&self) -> &[String] {
        self.controls
            .as_ref()
            .map_or(&[], PoseControls::gesture_ids)
    }

    #[cfg(test)]
    pub(crate) fn select_gesture(&mut self, slot: usize, ticks: u64) -> Result<()> {
        self.controls
            .as_mut()
            .ok_or("Missing gesture bank")?
            .layer
            .select_gesture(slot, ticks)?;
        Ok(())
    }

    pub(crate) fn gesture_hint(&self) -> Option<&str> {
        self.controls.as_ref().map(|g| g.hint.as_str())
    }

    pub(crate) fn current_view(&self) -> Option<crate::camera::third::View> {
        self.view
    }

    pub(crate) fn update_camera(
        &mut self,
        frame: Frame<'_>,
        script: Option<u64>,
        lean: Option<Side>,
    ) -> Result<()> {
        let Some(camera) = &mut self.follow else {
            return Ok(());
        };
        if let Some(i) = script {
            if self.last_script == Some(i) {
                return Ok(());
            }
            self.last_script = Some(i);
            match i {
                4 => camera.press(KeyCode::KeyQ),
                18 => camera.press(KeyCode::KeyE),
                26 | 34 => camera.press(KeyCode::KeyH),
                _ => {}
            }
        }
        if let Some(vm) = &mut self.viewmodel {
            vm.update_camera(frame.pitch, frame.yaw, frame.dt);
        }
        let (stance, pitch, dt) = (frame.stance, frame.pitch, frame.dt);
        let view = camera.update_held(frame, lean.filter(|_| !self.lean_blocked));
        self.look = Some(crate::look_pose::LookState::update(
            self.look,
            stance,
            pitch,
            view.lean_radians,
            dt,
        )?);
        self.observer = Observer {
            eye: view.eye,
            target: view.target,
        };
        self.view = Some(view);
        Ok(())
    }

    pub(crate) fn record_motion(
        &mut self,
        sample: &native_engine::player::MotionState,
        previous: [f32; 3],
    ) {
        if let Some(blend) = &mut self.ground {
            blend.record(sample);
            return;
        }
        let moving = sample.grounded
            && sample.mode == native_engine::player::MotionMode::Ground
            && sample.stance == native_engine::PlayerStance::Stand
            && sample.requested_moving
            && ((sample.position[0] - previous[0]).abs() > 1e-5
                || (sample.position[2] - previous[2]).abs() > 1e-5);
        self.mesh.record_motion(moving);
    }

    pub(crate) fn record_step_motion(
        &mut self,
        sample: &native_engine::motion_audio::MotionSoundSample,
        timing: native_engine::motion_audio::FootstepTiming,
    ) {
        // Follow the same ground and intent gates as the audio clock. In particular,
        // a blocked forward input can still schedule a step in this mode.
        let moving = sample.mode == native_engine::motion_audio::MotionMode::Ground
            && sample.stance == native_engine::stance::PlayerStance::Stand
            && sample.grounded
            && sample.requested_moving;
        self.mesh
            .record_step_motion(moving, sample.sprinting, timing);
    }

    pub(crate) fn sample_pose(&mut self, ticks: u64, alpha: f32) -> Result<()> {
        if let Some(vm) = &mut self.viewmodel {
            vm.present_sway(
                alpha,
                self.outfit
                    .as_ref()
                    .is_some_and(|o| o.gear.active.held.is_some()),
            );
        }
        if let Some(blend) = &self.ground {
            let body = self.view.filter(|v| v.show_body);
            self.mesh
                .set_look(body.and(self.look), body.map_or(0., |v| v.lean_radians));
            let hands = self
                .first_track
                .as_ref()
                .filter(|_| self.view.is_some_and(|v| !v.show_body));
            blend.sample(&mut self.mesh, self.controls.as_ref(), hands, ticks, alpha)?;
        } else {
            self.mesh.sample_pose(ticks, alpha)?;
        }
        if self.light.is_some() || self.outfit.is_some() {
            self.mesh.update_normals()?;
        }
        self.sample_held_parts()?;
        if let Some(o) = &mut self.outfit {
            o.gear.step_particles(&self.mesh, ticks, alpha)?;
        }
        Ok(())
    }

    fn sample_held_parts(&mut self) -> Result<()> {
        if let Some(o) = &mut self.outfit {
            let phase = self.mesh.overlay_phase().and_then(|(slot, time)| {
                let owner = self.controls.as_ref()?.layer.action_owner(slot)?;
                Some((owner, time))
            });
            o.gear.sample_parts(phase)?;
        }
        Ok(())
    }

    pub(crate) fn draw(
        &mut self,
        renderer: &mut Renderer,
        geometry: &SceneGeometry,
        feet: Vec3,
        yaw: f32,
        presented: u64,
    ) -> Result<DrawOutcome> {
        let extent = renderer.dimensions();
        if self.capture.is_some() {
            check_extent(extent)?;
            if self.attempts - presented >= 8 {
                return Err("Too many missed world preview presentations".into());
            }
        }
        self.attempts += 1;
        let handle = self.handle.as_ref().ok_or("Missing world mesh")?;
        let wardrobe = self
            .outfit
            .as_ref()
            .map(|o| (o.active.variant(), o.face_origin));
        let held = self.outfit.as_ref().and_then(|o| o.gear.draw_slot());
        let worlds = [placement(feet, yaw)?];
        let first = self.view.is_some_and(|v| !v.show_body);
        let hands = self
            .viewmodel
            .as_ref()
            .filter(|_| first)
            .map(|vm| vm.projection(&self.mesh, extent).map(|p| (p, vm.indices)))
            .transpose()?;
        let light = self.light.map(|l| l.for_yaw(yaw)).transpose()?;
        if let Some(view) = self.view
            && let Some(o) = &mut self.outfit
            && (o.gear.has_particles() || o.gear.paged.iter().any(Option::is_some))
            && (view.show_body || hands.is_some())
        {
            let clip_from_mesh = if let Some((projection, _)) = hands {
                projection
            } else {
                let clip = crate::renderer::validate_player_camera(
                    view.eye,
                    view.target,
                    view.up,
                    extent,
                )?;
                clip * glam::Mat4::from_cols_array(&worlds[0].to_cols())
            };
            let pages = o.gear.page_poses(&self.mesh, first, clip_from_mesh)?;
            renderer.page_pose_requests(pages.requests, pages.poses);
            if o.gear.has_particles() {
                o.gear
                    .prepare_particles(first, clip_from_mesh, extent, light)?;
            }
        } else {
            renderer.page_poses([None; 3]);
        }
        let (positions, particles, depth, portrait) = if let Some(o) = &mut self.outfit {
            o.gear.prepare_portrait(renderer.portrait_camera())?;
            o.sample_pose(&self.mesh, first)?;
            (
                [o.positions()],
                o.gear.particle_quads(),
                o.gear.particle_depth(),
                o.gear.portrait_quads(),
            )
        } else {
            ([self.mesh.positions()?], &[][..], 0., &[][..])
        };
        let frame = handle
            .frame(self.mesh.revision()?, &positions, &worlds)?
            .with_held(held)?
            .with_particles(particles, depth, portrait);
        let frame = match &self.surface {
            Some(surface) => {
                if let Some((page, origin)) = wardrobe {
                    frame.with_outfit_page(page, origin, surface.selected_face())?
                } else {
                    frame.with_surface_layer(surface.selected_face())?
                }
            }
            None => frame,
        };
        let frame = match light {
            Some(light) => frame
                .with_surface_light(light)?
                .with_normals(self.mesh.normals())?,
            None => frame,
        };
        let capture = self
            .capture
            .as_ref()
            .filter(|sink| presented + 1 == sink.limit)
            .map(|sink| sink.file.staged.as_path());
        let outcome = if self.follow.is_some() {
            let view = self.view.ok_or("Missing follow camera update")?;
            let visible = view.show_body || hands.is_some();
            let frame = if let Some((projection, indices)) = hands {
                frame.with_viewmodel(projection, indices)?
            } else {
                frame
            };
            self.hidden_attempts += u64::from(!visible);
            let result = renderer.draw_player_view(
                geometry,
                view.eye,
                view.target,
                view.up,
                capture,
                visible.then_some(&frame),
            )?;
            if result.presented {
                self.hidden_frames += u64::from(!view.show_body);
                self.viewmodel_frames += u64::from(hands.is_some());
                self.constrained_frames += u64::from(view.constrained);
            }
            result
        } else {
            renderer.draw_with_character(
                Some(geometry),
                self.observer.eye,
                self.observer.target,
                capture,
                &frame,
            )?
        };
        if outcome.presented && (capture.is_some() || self.capture.is_none()) {
            self.last = Some((feet, yaw, extent));
        }
        Ok(outcome)
    }

    pub(crate) fn complete(&self, renderer: &mut Renderer, presented: u64) -> Result<Value> {
        renderer.finish_character()?;
        let stats = renderer.character_stats();
        if renderer.character_installations() != 1
            || stats.mesh_count != 1
            || stats.index_uploads != 1
            || stats.uv_uploads != u64::from(self.surface.is_some())
            || stats.texture_uploads != u64::from(self.surface.is_some())
            || self.hidden_frames > presented
            || self.hidden_attempts > self.attempts
            || self.viewmodel_frames > self.hidden_frames
            || stats.completed_frames < presented - (self.hidden_frames - self.viewmodel_frames)
            || stats.completed_frames > self.attempts - self.hidden_attempts
            || stats.submitted_frames != stats.completed_frames
            || stats.held_draws > stats.submitted_frames
            || stats.submitted_draws != stats.completed_frames + stats.held_draws
            || stats.completed_draws != stats.submitted_draws
            || stats.position_frame_uploads != stats.completed_frames
        {
            return Err("Unexpected world mesh upload or completion counters".into());
        }
        let mut report = serde_json::to_value(stats)?;
        if let Some(totals) = renderer.particle_submissions() {
            report["item_particles"] = serde_json::to_value(totals)?;
        }
        Ok(report)
    }

    pub(crate) fn publish(self, stats: Value) -> Result<Value> {
        let errors = Renderer::validation_errors();
        let warnings = Renderer::validation_warnings();
        let losses = Renderer::character_cleanup_losses();
        if errors != 0 || warnings != 0 || losses != 0 {
            return Err(format!(
                "World preview teardown errors={errors} warnings={warnings} losses={losses}"
            )
            .into());
        }
        if self.capture.is_none() && self.last.is_none() {
            return Ok(
                json!({"schema":1,"live":true,"draw_attempts":self.attempts,"character_stats":stats}),
            );
        }
        let (feet, yaw, extent) = self.last.ok_or("Missing final world frame")?;
        let mut report = json!({
            "schema": 1, "frame_policy": "SoleUnitRootAtPresentationFeet",
            "pose_policy": self.mesh.pose_policy(), "cache_generation": character_cpu::hex(&self.mesh.generation),
            "root": self.mesh.frame_nodes[0], "selected_skin_ordinal": self.mesh.skin_ordinal,
            "vertices": self.mesh.positions()?.len(), "tint": TINT,
            "feet": feet.to_array(), "yaw_radians": yaw, "extent": extent,
            "observer_eye": self.observer.eye.to_array(), "observer_target": self.observer.target.to_array(),
            "draw_attempts": self.attempts, "character_stats": stats,
            "validation_warnings": warnings, "character_cleanup_losses": losses
        });
        if let Some(view) = self.view {
            report["player_view"] = json!({"body_visible":view.show_body,
                "look_pitch_degrees":self.look.map(|s|s.pitch_degrees()),
                "up":view.up.to_array(),"lean_degrees":view.lean_radians.to_degrees(),
                "viewmodel_frames":self.viewmodel_frames, "viewmodel_indices":self.viewmodel.as_ref().map(|vm|vm.indices),"distance":view.distance,
                "shoulder":view.shoulder,"constrained":view.constrained,"constrained_frames":self.constrained_frames,
                "hidden_frames":self.hidden_frames,"vertical_fov_degrees":crate::renderer::PLAYER_FOV,"near":crate::projection::player_near(extent, crate::renderer::PLAYER_FOV)});
        }
        if let Some(capture) = &self.capture {
            let mut png = image::inspect_world(&capture.file.staged, extent)?;
            if self.surface.is_some() {
                png.as_object_mut()
                    .ok_or("Expected PNG report object")?
                    .remove("tint_candidates");
            }
            report["png"] = png;
        } else {
            report["live"] = json!(true);
        }
        if let Some(key) = self.preview_sha256 {
            report["preview_sha256"] = json!(character_cpu::hex(&key));
        }
        if let Some(surface) = self.surface {
            report
                .as_object_mut()
                .ok_or("Expected world report object")?
                .remove("tint");
            report["surface"] = surface.into_report();
            if let Some(light) = self.light {
                report["surface"]["light"] = json!({
                    "world_direction_ambient": light.for_yaw(0.)?,
                    "model_direction_ambient": light.for_yaw(yaw)?,
                });
            }
        }
        if let Some(mut sample) = self.mesh.pose_sample() {
            // Captures stop at the final presentation. Live mode reports the latest sample.
            sample["local_instance_revision"] = json!(self.mesh.revision()?);
            if let Some(cycles) = &self.ground {
                sample["clip_names"] = cycles.names();
            }
            if let Some(controls) = &self.controls {
                controls.describe(&mut sample);
            }
            report["pose_sample"] = sample;
        }
        if let Some(capture) = self.capture {
            capture.file.publish()?;
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires NATIVE_INTERACTION_PROFILE with a follow camera"]
    fn local_resume_follow_replaces_only_an_existing_camera() {
        use crate::camera::third::Start;
        let mut view = crate::dashboard::held_test_preview();
        for start in [Start::First, Start::Left] {
            view.restore_follow(Follow::new(start)).unwrap();
            assert_eq!(
                view.follow.as_ref().unwrap().third_person(),
                start == Start::Left
            );
        }
        view.follow = None;
        assert!(view.restore_follow(Follow::new(Start::Right)).is_err());
        assert!(view.follow.is_none());
    }

    #[test]
    #[ignore = "requires the local nine-cycle player with gestures"]
    fn local_ladder_cycles_and_gesture_interruption_without_renderer_or_audio() {
        use clap::Parser;
        use native_engine::player::{MotionMode, MotionState};
        let path = std::env::var("UNTURNED_GROUND_PREVIEW").unwrap();
        let hash = std::env::var("UNTURNED_GROUND_SHA256").unwrap();
        let args = Args::try_parse_from([
            "client",
            "--character-live",
            "--character-preview",
            &path,
            "--character-preview-sha256",
            &hash,
            "--player-view",
            "right",
        ])
        .unwrap();
        let mut preview = Preview::prepare(&args).unwrap().unwrap();
        let mut tick = 0;
        for (mode, desired, speed, slot) in [
            (MotionMode::Ground, true, 0., 1),
            (MotionMode::Climb, true, 2.25, 8),
            (MotionMode::Climb, false, 0., 7),
            (MotionMode::Climb, true, -2.25, 8),
            (MotionMode::Climb, true, 0., 8),
            (MotionMode::Ground, false, 0., 0),
        ] {
            if tick == 15 {
                preview.select_gesture(0, tick).unwrap();
            }
            if tick == 30 {
                preview.select_gesture(1, tick).unwrap();
            }
            if tick == 45 {
                preview.clear_pose_action();
            }
            for _ in 0..15 {
                tick += 1;
                let state = MotionState {
                    position: [0., speed / 60., 0.],
                    stance: native_engine::PlayerStance::Stand,
                    requested_moving: desired,
                    mode,
                    grounded: mode == MotionMode::Ground,
                    sprinting: false,
                };
                preview.record_motion(&state, [0.; 3]);
                preview.sample_pose(tick, 1.).unwrap();
            }
            let pose = preview.mesh.pose_sample().unwrap();
            assert_eq!(pose["weights"][slot], 1.);
            assert_eq!(pose["weights"].as_array().unwrap().len(), 9);
            assert_eq!(
                pose["gesture"]["slot"].as_u64(),
                match tick {
                    30 => Some(0),
                    45 => Some(1),
                    _ => None,
                }
            );
            assert!(
                preview
                    .mesh
                    .positions()
                    .unwrap()
                    .iter()
                    .flatten()
                    .all(|v| v.is_finite())
            );
        }
    }

    #[test]
    #[ignore = "requires local animation set with a third gesture"]
    fn local_set_plays_third_gesture_and_independent_cycle() {
        use clap::Parser;
        let path = std::env::var("UNTURNED_GROUND_PREVIEW").unwrap();
        let hash = std::env::var("UNTURNED_GROUND_SHA256").unwrap();
        let args = Args::try_parse_from([
            "client",
            "--character-live",
            "--character-preview",
            &path,
            "--character-preview-sha256",
            &hash,
            "--player-view",
            "right",
        ])
        .unwrap();
        let mut p = Preview::prepare(&args).unwrap().unwrap();
        assert_eq!(p.gesture_ids()[2], "test_both");
        p.select_gesture(2, 0).unwrap();
        let state = native_engine::Player::spawn([0., 2., 0.])
            .motion_state(native_engine::PlayerInput::default());
        p.record_motion(&state, [0.; 3]);
        p.sample_pose(14, 1.).unwrap();
        let sample = p.mesh.pose_sample().unwrap();
        assert_eq!(sample["gesture"]["slot"], 2);
        assert_eq!(sample["weights"].as_array().unwrap().len(), 10);
        assert_eq!(sample["weights"][9], 1.);
        p.clear_pose_action();
        p.sample_pose(15, 1.).unwrap();
        assert!(p.mesh.pose_sample().unwrap().get("gesture").is_none());
    }

    #[test]
    fn positive_yaw_turns_forward_toward_positive_x_around_the_feet() {
        let feet = Vec3::new(4., -2., 11.);
        let world = placement(feet, std::f32::consts::FRAC_PI_2).unwrap();
        for (local, expected) in [
            ([0.; 3], feet),
            ([0., 0., -1.], feet + Vec3::X),
            ([2., 3., 0.], feet + Vec3::new(0., 3., 2.)),
        ] {
            let actual = Vec3::from_array(world.transform_point(local).unwrap());
            assert!(actual.distance(expected) < 1e-5);
        }
        assert!(placement(feet, f32::NAN).is_err());
    }

    #[test]
    fn observer_requires_bounded_coordinates_and_a_well_defined_right_axis() {
        for raw in [
            "0,1,2,3,4",
            "0,1,2,3,4,5,6",
            "NaN,0,0,1,2,3",
            "0,0,0,inf,1,2",
            "0,0,0,0,0,0",
            "0,1,0,0,2,0",
            "0,0,0,1,100000,0",
            "100001,0,0,1,1,1",
        ] {
            assert!(raw.parse::<Observer>().is_err(), "{raw}");
        }
        assert!("-4,2,14,0,1,10".parse::<Observer>().is_ok());
    }
}
