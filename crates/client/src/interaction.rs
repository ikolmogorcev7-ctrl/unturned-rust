//! Local interaction focus. The visible ray chooses a target, but a second
//! test from the simulated player authorizes activation on the next tick.
//! SDK c8f74c43 PlayerInteract:182–234, InteractableLadder:46–110,
//! PlayerStance:184–198,438–534. See LICENSE.txt and THIRDPARTYNOTICES.txt.
use crate::{
    App,
    camera::{CameraMotion, obstruction::sphere_distance, third::View},
};
use glam::Vec3;
use native_engine::{
    Aabb, Capsule, PLAYER_HALF_WIDTH, PLAYER_HEIGHT, Player, PlayerInput,
    collision::StaticTriangleScene,
    ladder::{LadderHit, LadderInput, LadderVolume, target_ladder},
    terrain::HeightField,
};
use std::time::{Duration, Instant};
use winit::keyboard::KeyCode;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Binding {
    #[default]
    F,
    P,
}
impl Binding {
    pub fn key(self) -> KeyCode {
        match self {
            Self::F => KeyCode::KeyF,
            Self::P => KeyCode::KeyP,
        }
    }
    pub fn label_id(self) -> &'static str {
        match self {
            Self::F => "climb_f",
            Self::P => "climb_p",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::F => "Climb [F]",
            Self::P => "Climb [P]",
        }
    }
}

/// A visible interaction prompt. The selected collider can outlive a camera
/// frame, but its projection cannot. See PlayerInteract:300–309,552–584 and
/// PlayerUI:900–922. Tutorial provides the transform origin for each section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hint {
    pub key: Binding,
    pub anchor_px: [f32; 2],
}

impl Hint {
    fn project(key: Binding, ladder: &LadderVolume, camera: View, size: [u32; 2]) -> Option<Self> {
        let vp =
            crate::renderer::validate_player_camera(camera.eye, camera.target, camera.up, size)
                .ok()?;
        let clip = vp * Vec3::from_array(ladder.anchor()).extend(1.);
        if !clip.is_finite() || clip.w <= 0. || clip.z < 0. || clip.z > clip.w {
            return None;
        }
        let [w, h] = size.map(|n| n as f32);
        let anchor_px = [
            (1. + clip.x / clip.w) * w * 0.5,
            (1. - clip.y / clip.w) * h * 0.5,
        ];
        Some(Self { key, anchor_px })
    }
}

#[derive(Clone, Copy)]
struct Focus {
    view: View,
    index: usize,
}

#[derive(Default)]
pub(crate) struct Interaction {
    focus: Option<Focus>,
    held: bool,
    pending: Option<Focus>,
    hovered: Option<(View, LadderHit)>,
    sampled: Option<Instant>,
    suspended: bool,
}
impl Interaction {
    // PlayerInteract:410-487 uses the focus at release, even if the
    // player started holding the key before pointing at the ladder.
    pub fn key_event(&mut self, pressed: bool) {
        if self.held && !pressed && !self.suspended {
            self.pending = self.focus;
        }
        self.held = pressed;
    }
    pub fn cancel_press(&mut self) {
        self.held = false;
        self.pending = None;
        self.focus = None;
    }
    pub fn set_focused(&mut self, focused: bool) {
        self.cancel();
        self.suspended = !focused;
    }
    fn sample_due(&self, now: Instant) -> bool {
        self.sampled
            .is_none_or(|t| now.saturating_duration_since(t) > Duration::from_millis(100))
    }
    pub fn cancel(&mut self) {
        *self = Self::default();
    }
}

struct Scene<'a> {
    ladders: &'a [LadderVolume],
    boxes: &'a [Aabb],
    triangles: &'a StaticTriangleScene,
    terrain: &'a HeightField,
}
struct Entry {
    index: usize,
    feet: [f32; 3],
    yaw: f32,
}
const REACH: f32 = 4.;
const RADIUS: f64 = PLAYER_HALF_WIDTH as f64;

impl Scene<'_> {
    fn clear(&self, from: Vec3, to: Vec3, radius: f64) -> bool {
        let path = to - from;
        let Some(dir) = path.try_normalize() else {
            return false;
        };
        sphere_distance(
            from,
            dir,
            path.length(),
            self.boxes,
            Some(self.triangles),
            Some(self.terrain),
            radius,
        ) >= path.length()
    }

    fn hover(&self, player: &Player, view: View) -> Option<LadderHit> {
        if self.ladders.is_empty() || player.is_climbing() {
            return None;
        }
        let focus = target_ladder(
            self.ladders,
            view.eye.to_array(),
            (view.target - view.eye).to_array(),
            if view.show_body { 6. } else { REACH },
        )?;
        self.clear(view.eye, Vec3::from_array(focus.point), 0.00001)
            .then_some(focus)
    }

    fn entry(&self, player: &Player, view: View) -> Option<Entry> {
        self.approach(player, self.hover(player, view)?)
    }

    fn approach(&self, player: &Player, focus: LadderHit) -> Option<Entry> {
        if !player.stance().can_enter_ladder() {
            return None;
        }
        let point = Vec3::from_array(focus.point);
        let eye = Vec3::from_array(player.position) + Vec3::Y * player.eye_height();
        let hit = target_ladder(
            self.ladders,
            eye.to_array(),
            (point - eye).to_array(),
            REACH,
        )?;
        if hit.ladder_index != focus.ladder_index
            || !self.ladders[hit.ladder_index].is_climb_face(hit.normal)
        {
            return None;
        }
        let ladder = &self.ladders[hit.ladder_index];
        let contact = ladder.sphere_contact(eye.to_array(), hit.point, RADIUS)?;
        let target = Vec3::from_array(hit.point);
        let swept = eye + (target - eye).try_normalize()? * contact;
        if !self.clear(eye, target, 0.00001) || !self.clear(eye, swept, RADIUS) {
            return None;
        }

        // Check the whole arrival volume, including the 0.5 m raised start.
        // Leave the usual feet ray to centre the player and enter climb mode.
        let normal = Vec3::from_array(hit.normal);
        let base = Vec3::from_array(ladder.anchor()).with_y(target.y - 1.1) + normal * 0.65;
        let height = PLAYER_HEIGHT + 0.6;
        let feet = base + Vec3::Y * 0.5;
        let clearance = Capsule::new(
            (base + Vec3::Y * 0.01).as_dvec3().to_array(),
            f64::from(height - 0.01),
            RADIUS,
        )
        .ok()?;
        if self.terrain.height_at(base.x, base.z)? > base.y + 0.01
            || self.boxes.iter().any(|b| clearance.overlaps_aabb(b))
            || self.triangles.first_overlap_capsule(&clearance).is_some()
            || !self.clear(target, base + Vec3::Y * (0.5 * height), 0.00001)
        {
            return None;
        }
        let yaw = (-normal.x).atan2(normal.z);
        let attach = native_engine::ladder::detect_ladder(
            self.ladders,
            feet.to_array(),
            [yaw.sin(), -yaw.cos()],
        )?;
        (attach.ladder_index == hit.ladder_index).then_some(Entry {
            index: hit.ladder_index,
            feet: feet.to_array(),
            yaw,
        })
    }

    fn activate(&self, player: &mut Player, focus: Focus, forward: f32) -> Option<f32> {
        let entry = self.entry(player, focus.view)?;
        if entry.index != focus.index {
            return None;
        }
        let mut candidate = player.clone();
        candidate.position = entry.feet;
        let facing = [entry.yaw.sin(), -entry.yaw.cos()];
        candidate.step_on_scene_with_ladders(
            PlayerInput {
                wish_direction: facing.map(|v| v * forward),
                ..Default::default()
            },
            LadderInput {
                view_forward: facing,
                forward,
            },
            self.boxes,
            self.terrain,
            self.triangles,
            self.ladders,
        );
        // No partial teleport or turn on a failed automatic attachment.
        if candidate.climbing_ladder_index() != Some(entry.index) {
            return None;
        }
        *player = candidate;
        Some(entry.yaw)
    }
}

impl App {
    fn interaction_enabled(&self) -> bool {
        // A held pose is not an equipment lock. The change to Climb
        // ends Surrender and T-Pose through HeldActions::resolve.
        !self.menu.is_open() && !self.resized && !self.interaction.suspended
    }

    pub(crate) fn update_focus(&mut self, view: Option<View>) -> Option<Hint> {
        let now = Instant::now();
        self.interaction.focus = None;
        if self.interaction.suspended
            || self.resized
            || self.player.is_climbing()
            || self.ladders.is_empty()
        {
            self.interaction.sampled = None;
            self.interaction.hovered = None;
            return None;
        }
        let view = view?;
        let scene = Scene {
            ladders: &self.ladders,
            boxes: &self.world.obstacles,
            terrain: self.terrain.as_ref()?,
            triangles: self.triangle_scene.as_ref()?,
        };
        // PlayerInteract refreshes focus at >100 ms intervals. Stance,
        // cursor and physical reach can change between those samples.
        if self.interaction.sample_due(now) {
            self.interaction.hovered = scene.hover(&self.player, view).map(|hit| (view, hit));
            self.interaction.sampled = Some(now);
        }
        let (sampled_view, hit) = self.interaction.hovered?;
        if !self.interaction_enabled() {
            return None;
        }
        let index = scene.approach(&self.player, hit)?.index;
        // Preserve the sampled ray for activation. A prompt never requests
        // a silhouette, and visibility on screen does not grant physical access.
        self.interaction.focus = Some(Focus {
            view: sampled_view,
            index,
        });
        Hint::project(
            self.args.interact_key,
            &scene.ladders[index],
            view,
            self.renderer.as_ref()?.dimensions(),
        )
    }

    pub(crate) fn activate_focus(&mut self, forward: f32) -> bool {
        let Some(focus) = self.interaction.pending.take() else {
            return false;
        };
        if !self.interaction_enabled() {
            return false;
        }
        let (Some(terrain), Some(triangles)) = (&self.terrain, &self.triangle_scene) else {
            return false;
        };
        let scene = Scene {
            ladders: &self.ladders,
            boxes: &self.world.obstacles,
            terrain,
            triangles,
        };
        let Some(yaw) = scene.activate(&mut self.player, focus, forward) else {
            return false;
        };
        self.interaction.cancel();
        self.yaw = yaw;
        self.camera_motion = CameraMotion::new(self.player.position);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ladder() -> LadderVolume {
        LadderVolume::new(
            [0., 2., 0.],
            [0., 2., 0.],
            [0.575, 0.075, 2.],
            [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
        )
        .unwrap()
    }
    fn view(eye: Vec3, dir: Vec3, third: bool) -> View {
        View {
            eye,
            target: eye + dir,
            show_body: third,
            up: Vec3::Y,
            lean_radians: 0.,
            distance: 0.,
            constrained: false,
            shoulder: 1.,
        }
    }
    #[test]
    fn prompt_follows_transform_on_every_frame_with_both_cameras() {
        let mut section = ladder();
        for third in [false, true] {
            for size in [[1280, 720], [3440, 1440], [1281, 721]] {
                let [w, h] = size.map(|n| n as f32);
                let eye = Vec3::new(0., 2., 3.);
                let centered = view(eye, -Vec3::Z, third);
                let project = |v| Hint::project(Binding::P, &section, v, size).unwrap();
                let origin = project(centered);
                assert_eq!(origin.key, Binding::P);
                assert_eq!(origin.anchor_px, [w / 2., h / 2.]);
                let pan = view(eye, Vec3::new(0.1, 0., -1.), third);
                assert!(project(pan).anchor_px[0] < w / 2.);
                let tilt = view(eye, Vec3::new(0., 0.1, -1.), third);
                assert!(project(tilt).anchor_px[1] > h / 2.);
                let mut rolled = centered;
                rolled.up = Vec3::X;
                rolled.eye.x = 0.3;
                rolled.target.x = 0.3;
                assert!(project(rolled).anchor_px[1] > h / 2.);
            }
        }
        let v = view(Vec3::new(0., 2., 3.), -Vec3::Z, false);
        assert!(Hint::project(Binding::F, &section, v, [0, 720]).is_none());
        assert!(
            Hint::project(Binding::F, &section, view(v.eye, Vec3::Z, true), [800, 600]).is_none()
        );
        // Collider centre and transform are distinct in the scene contract.
        section = LadderVolume::new(
            [0., 2.5, 0.],
            section.center(),
            [0.575, 0.075, 2.],
            [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
        )
        .unwrap();
        assert!(
            Hint::project(Binding::F, &section, v, [800, 600])
                .unwrap()
                .anchor_px[1]
                < 300.
        );
    }
    fn setup() -> (HeightField, StaticTriangleScene, [LadderVolume; 1]) {
        (
            HeightField::new([-10.; 2], 1., [21, 21], vec![0.; 441]).unwrap(),
            StaticTriangleScene::new(vec![]).unwrap(),
            [ladder()],
        )
    }
    #[test]
    fn one_press_enters_from_either_side_then_normal_control_takes_over() {
        let (terrain, triangles, ladders) = setup();
        let scene = Scene {
            terrain: &terrain,
            triangles: &triangles,
            ladders: &ladders,
            boxes: &[],
        };
        for third in [false, true] {
            for side in [-1., 1.] {
                let mut player = Player::spawn_on_terrain([0., 0., 3. * side], &terrain);
                let eye = Vec3::new(0., player.eye_height(), side * if third { 5. } else { 3. });
                let view = view(eye, -side * Vec3::Z, third);
                let entry = scene.entry(&player, view).unwrap();
                let focus = Focus {
                    view,
                    index: entry.index,
                };
                let yaw = scene.activate(&mut player, focus, 0.).unwrap();
                assert!((yaw.cos() - side).abs() < 0.0001);
                assert_eq!(player.climbing_ladder_index(), Some(0));
                assert!((player.position[2] - side * 0.5).abs() < 0.0001);
                assert!((player.position[1] - (player.eye_height() - 0.6)).abs() < 0.0001);
                let start = player.clone();
                assert!(scene.activate(&mut player, focus, 1.).is_none());
                assert_eq!(player, start);
                player.step_on_scene_with_ladders(
                    PlayerInput::default(),
                    LadderInput {
                        view_forward: [0., -side],
                        forward: 1.,
                    },
                    &[],
                    &terrain,
                    &triangles,
                    &ladders,
                );
                assert!((player.position[1] - start.position[1] - 0.0375).abs() < 0.0001);
            }
        }
    }

    #[test]
    fn range_uses_player_and_camera_and_revalidates_the_displayed_target() {
        let (terrain, triangles, ladders) = setup();
        let scene = Scene {
            terrain: &terrain,
            triangles: &triangles,
            ladders: &ladders,
            boxes: &[],
        };
        let mut player = Player::spawn_on_terrain([0., 0., 3.], &terrain);
        let eye = Vec3::new(0., player.eye_height(), 5.);
        assert!(scene.entry(&player, view(eye, -Vec3::Z, false)).is_none());
        assert!(
            scene
                .entry(&player, view(eye + Vec3::Z * 1.1, -Vec3::Z, true))
                .is_none()
        );
        assert!(scene.entry(&player, view(eye, Vec3::Z, true)).is_none());
        assert!(scene.entry(&player, view(eye, Vec3::NAN, true)).is_none());
        let view = view(eye, -Vec3::Z, true);
        assert!(scene.entry(&player, view).is_some());
        assert!(
            scene
                .activate(&mut player, Focus { view, index: 1 }, 0.)
                .is_none()
        );
        player.position[2] = 4.2;
        let old = player.clone();
        assert!(
            scene
                .activate(&mut player, Focus { view, index: 0 }, 0.)
                .is_none()
        );
        assert_eq!(player, old);
        player.position[2] = 3.;
        for stance in [
            native_engine::PlayerStance::Crouch,
            native_engine::PlayerStance::Prone,
        ] {
            player.request_stance(stance);
            player.step(PlayerInput::default(), &[]);
            assert_eq!(player.stance(), stance);
            assert!(scene.hover(&player, view).is_some());
            assert!(scene.entry(&player, view).is_none());
        }
    }

    #[test]
    fn a_line_through_a_slot_is_not_enough_and_arrival_needs_clearance() {
        let (terrain, triangles, ladders) = setup();
        let mut player = Player::spawn_on_terrain([0., 0., 3.], &terrain);
        let eye = Vec3::new(0., player.eye_height(), 3.);
        let focus = Focus {
            view: view(eye, -Vec3::Z, false),
            index: 0,
        };
        for wall in [
            Aabb {
                min: [-1., 0., 2.],
                max: [1., 3., 2.01],
            },
            Aabb {
                min: [0.22, 0., 2.],
                max: [0.3, 3., 2.01],
            },
            Aabb {
                min: [-1., 2.8, 0.4],
                max: [1., 3., 0.8],
            },
            Aabb {
                min: [-1., 0., 0.4],
                max: [1., 0.85, 0.8],
            },
        ] {
            let scene = Scene {
                terrain: &terrain,
                triangles: &triangles,
                ladders: &ladders,
                boxes: &[wall],
            };
            let old = player.clone();
            assert!(scene.entry(&player, focus.view).is_none());
            assert!(scene.activate(&mut player, focus, 0.).is_none());
            assert_eq!(player, old);
        }
        let triangles =
            StaticTriangleScene::new(vec![[[-1., 0., 2.], [1., 0., 2.], [0., 4., 2.]]]).unwrap();
        let scene = Scene {
            terrain: &terrain,
            triangles: &triangles,
            ladders: &ladders,
            boxes: &[],
        };
        assert!(scene.entry(&player, focus.view).is_none());
    }
    #[test]
    fn sampled_focus_uses_strict_interval_and_focus_loss_cancels_the_press() {
        let start = Instant::now();
        let mut i = Interaction {
            sampled: Some(start),
            ..Default::default()
        };
        assert!(!i.sample_due(start + Duration::from_millis(100)));
        assert!(i.sample_due(start + Duration::from_millis(100) + Duration::from_nanos(1)));
        i.focus = Some(Focus {
            view: view(Vec3::Z, -Vec3::Z, false),
            index: 0,
        });
        i.key_event(true);
        i.set_focused(false);
        i.key_event(false);
        assert!(i.suspended && i.pending.is_none() && i.hovered.is_none());
        i.set_focused(true);
        assert!(i.sample_due(start));
    }

    #[test]
    fn side_faces_and_distant_targets_can_be_sampled_without_allowing_entry() {
        let (terrain, triangles, ladders) = setup();
        let scene = Scene {
            terrain: &terrain,
            triangles: &triangles,
            ladders: &ladders,
            boxes: &[],
        };
        for (feet, dir) in [([3., 0., 0.], -Vec3::X), ([0., 0., 5.], -Vec3::Z)] {
            let player = Player::spawn_on_terrain(feet, &terrain);
            let view = view(
                Vec3::from_array(feet) + Vec3::Y * player.eye_height(),
                dir,
                true,
            );
            assert!(scene.hover(&player, view).is_some());
            assert!(scene.entry(&player, view).is_none());
        }
    }

    #[test]
    fn cancel_drops_the_pending_press_and_rebinding_changes_the_hint() {
        let mut i = Interaction {
            focus: Some(Focus {
                view: view(Vec3::Z, -Vec3::Z, false),
                index: 0,
            }),
            ..Default::default()
        };
        i.key_event(true);
        assert!(i.pending.is_none());
        // While F is held, the player can point at a different section.
        i.focus.as_mut().unwrap().index = 1;
        i.key_event(false);
        assert_eq!(i.pending.map(|f| f.index), Some(1));
        i.cancel();
        i.key_event(true);
        i.cancel_press();
        i.key_event(false);
        assert!(i.focus.is_none() && i.pending.is_none());
        assert_eq!(Binding::default().key(), KeyCode::KeyF);
        assert_eq!(Binding::P.key(), KeyCode::KeyP);
        assert_eq!(Binding::P.label(), "Climb [P]");
    }
}
