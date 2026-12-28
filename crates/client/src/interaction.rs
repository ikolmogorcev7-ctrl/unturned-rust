//! Only fixed simulation steps publish the interaction target. The overlay
//! can project it many times or never, without changing the next command.
//! SDK c8f74c43 PlayerInteract:182–234, InteractableLadder:46–110,
//! PlayerStance:184–198,438–534. See LICENSE.txt and THIRDPARTYNOTICES.txt.
use crate::{
    App,
    camera::{CameraMotion, obstruction::sphere_distance, third::View},
};
use glam::Vec3;
#[cfg(test)]
use native_engine::{Aabb, PlayerInput, ladder::LadderInput};
use native_engine::{
    Player,
    collision::StaticTriangleScene,
    ladder::{LadderHit, LadderVolume},
    terrain::HeightField,
};
use std::time::Duration;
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
    fn climb_label(self) -> Label {
        match self {
            Self::F => Label {
                id: "climb_f",
                text: "Climb [F]",
            },
            Self::P => Label {
                id: "climb_p",
                text: "Climb [P]",
            },
        }
    }
}

#[cfg(test)]
mod busy;
mod camera_input;
mod items;
pub(crate) use camera_input::CameraInput;
use items::Candidate;
use native_engine::inventory::Item;
mod prompt;
use prompt::Target;
pub(crate) use prompt::{Hint, Label};

#[derive(Clone, Copy)]
struct Hover {
    hit: LadderHit,
    center: Vec3,
}

#[cfg(test)]
#[derive(Clone, Copy)]
struct Focus {
    view: InteractionRay,
    index: usize,
}

#[derive(Clone, Copy)]
enum Choice {
    Ladder(usize),
    Item { item: Item },
}
#[derive(Default)]
pub(crate) struct Interaction {
    focus: Option<Choice>,
    held: Option<Duration>,
    pending: Option<Choice>,
    hovered: Option<Candidate>,
    sampled: Option<Duration>,
    suspended: bool,
}
impl Interaction {
    // PlayerInteract:410-487 uses the focus at release, even if the
    // player started holding the key before pointing at the ladder.
    pub(crate) fn key_at(&mut self, pressed: bool, now: Duration) {
        if self.suspended {
            return;
        }
        if pressed {
            self.held.get_or_insert(now);
        } else if let Some(start) = self.held.take() {
            // Single-player hold is reserved for salvage, never repeat pickup.
            self.pending = (now.saturating_sub(start) <= Duration::from_secs(1))
                .then_some(self.focus)
                .flatten();
        }
    }
    fn take_at_tick(&mut self, enabled: bool, actions: TurnActions) -> Option<Choice> {
        // Release is a one-tick request. A refusal must not become a
        // new pickup or ladder activation when the hands become free.
        self.pending
            .take()
            .filter(|_| enabled && actions.can_interact())
    }

    #[cfg(test)]
    pub(crate) fn release_ladder(&mut self, index: usize, actions: TurnActions) -> Option<usize> {
        self.focus = Some(Choice::Ladder(index));
        self.key_at(true, Duration::ZERO);
        self.key_at(false, Duration::ZERO);
        let release = self.take_at_tick(true, actions);
        assert!(self.pending.is_none());
        match release {
            Some(Choice::Ladder(i)) => Some(i),
            _ => None,
        }
    }

    pub fn selected_item(&self) -> Option<Item> {
        match self.focus {
            Some(Choice::Item { item, .. }) => Some(item),
            _ => None,
        }
    }
    pub fn cancel_press(&mut self) {
        self.held = None;
        self.pending = None;
        self.focus = None;
    }
    pub fn set_focused(&mut self, focused: bool) {
        self.cancel();
        self.suspended = !focused;
    }
    fn sample_due(&self, now: Duration) -> bool {
        self.sampled
            .is_none_or(|t| now.saturating_sub(t) > Duration::from_millis(100))
    }
    /// Only a ladder needs the personal eye between 100 ms samples.
    /// A cached item is resolved by ID until the next sample or release.
    fn sample_sight(
        &self,
        sample: bool,
        inventory: bool,
        cast: impl FnOnce() -> native_engine::camera::Sight,
    ) -> Option<native_engine::camera::Sight> {
        (sample || (!inventory && matches!(self.hovered, Some(Candidate::Ladder(_))))).then(cast)
    }
    pub fn cancel(&mut self) {
        *self = Self {
            suspended: self.suspended,
            ..Self::default()
        };
    }
}

struct Scene<'a> {
    ladders: &'a [LadderVolume],
    boxes: &'a dyn native_engine::BoxSource,
    triangles: &'a StaticTriangleScene,
    terrain: &'a HeightField,
}
use native_engine::{
    ground::InteractionRay,
    simulation::{TurnActions, TurnInput, reach::Reach},
};
const RAY_RADIUS: f64 = 0.00001;
impl Scene<'_> {
    fn geometry(&self) -> native_engine::ground::DropWorld<'_> {
        native_engine::ground::DropWorld {
            boxes: self.boxes,
            terrain: Some(self.terrain),
            triangles: Some(self.triangles),
        }
    }

    fn reach(&self) -> Reach<'_> {
        Reach {
            sight: self.boxes,
            ladders: self.ladders,
            boxes: self.boxes,
            terrain: self.terrain,
            triangles: self.triangles,
        }
    }
    #[cfg(test)]
    fn hover(&self, player: &Player, view: InteractionRay) -> Option<LadderHit> {
        self.reach().hover(player, view)
    }

    #[cfg(test)]
    fn sample(&self, player: &Player, view: InteractionRay) -> Option<Hover> {
        Some(self.label(self.hover(player, view)?))
    }

    fn label(&self, hit: LadderHit) -> Hover {
        let volume = &self.ladders[hit.ladder_index];
        let target = Target::from_box(volume.center(), volume.axes(), volume.half_extents());
        // Ladder triggers are separate from solid scene geometry. Sample the
        // exposed span here, never in the render loop or the activation path.
        let center = target.exposed_center(
            Vec3::from_array(hit.point),
            Vec3::from_array(hit.normal),
            |origin, dir, length| {
                sphere_distance(
                    origin,
                    dir,
                    length,
                    self.boxes,
                    Some(self.triangles),
                    Some(self.terrain),
                    RAY_RADIUS,
                )
            },
        );
        Hover { hit, center }
    }

    #[cfg(test)]
    fn entry(
        &self,
        player: &Player,
        view: InteractionRay,
    ) -> Option<native_engine::simulation::reach::Entry> {
        self.reach().entry(player, view)
    }
    #[cfg(test)]
    fn activate(&self, player: &mut Player, focus: Focus, forward: f32) -> Option<f32> {
        // These synthetic observer rays exercise hover independently.
        // Releasing the key must still go through the player's own controls.
        let dir = focus.view.direction;
        TurnInput::from_axes(
            dir.x.atan2(-dir.z),
            dir.y.asin(),
            [0., forward],
            false,
            false,
        )
        .aiming(&Default::default(), None, None, self.geometry())
        .enter_ladder(player, focus.index, &self.reach(), None)
    }
}

impl App {
    /// The release boundary is expressed in completed ticks *before*
    /// this command. A skipped picture cannot prolong a lean.
    pub(crate) fn held_lean(&self, before: u64) -> Option<crate::camera::lean::Side> {
        self.interaction_aim.follow()?;
        if self.menu.is_open() || self.dashboard.open() || self.interaction.suspended {
            None
        } else if self.args.player_smoke {
            self.args
                .lean_smoke
                .filter(|_| self.args.lean_release_at.is_none_or(|t| before < t))
        } else {
            self.args.lean_keys.held(&self.keys)
        }
    }

    pub(crate) fn choose_shoulder(&mut self, side: crate::camera::lean::Side, at: Duration) {
        let CameraInput::Player(aim) = &mut self.interaction_aim else {
            return;
        };
        self.last_shoulder_press = Some(at);
        aim.choose_side(side);
        if let Some(preview) = &mut self.preview {
            preview.select_shoulder(side);
        }
    }

    pub(crate) fn view_key(&mut self, key: KeyCode) -> Result<(), Box<dyn std::error::Error>> {
        if key == KeyCode::KeyH
            && let CameraInput::Player(aim) = &mut self.interaction_aim
        {
            aim.press(key);
        }
        if let Some(preview) = &mut self.preview {
            preview.press(key, self.player_ticks)?;
        }
        Ok(())
    }

    pub(crate) fn script_view(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        use crate::camera::lean::Side;
        let at = native_engine::simulation::clock::deadline(self.player_ticks);
        match self.player_ticks {
            0 => {
                if let Some(side) = self.args.lean_smoke {
                    self.choose_shoulder(side, at)
                }
            }
            4 if self.args.view_smoke => self.choose_shoulder(Side::Left, at),
            18 if self.args.view_smoke => self.choose_shoulder(Side::Right, at),
            26 | 34 if self.args.view_smoke => self.view_key(KeyCode::KeyH)?,
            _ => {}
        }
        Ok(())
    }

    fn interaction_enabled(&self) -> bool {
        // A held pose is not an equipment lock. The change to Climb
        // ends Surrender and T-Pose through HeldActions::resolve.
        self.interaction_aim.can_focus()
            && !self.menu.is_open()
            && !self.dashboard.open()
            && !self.interaction.suspended
    }

    /// Sample only the confirmed aim. A resize, a skipped redraw, or an
    /// interpolated view cannot grant or suppress an interaction.
    pub(crate) fn tick_focus(&mut self, held: Option<native_engine::camera::Shoulder>) {
        let inventory = self.dashboard.inventory_open();
        if !self.life.alive()
            || !self.interaction_aim.can_focus()
            || self.interaction.suspended
            || (self.dashboard.open() && !inventory)
            || self.menu.is_open()
        {
            self.interaction.cancel();
            return;
        }
        let (Some(terrain), Some(triangles)) = (&self.terrain, &self.triangle_scene) else {
            self.interaction.cancel();
            return;
        };
        let scene = Scene {
            ladders: &self.ladders,
            boxes: &self.world.obstacles,
            terrain,
            triangles,
        };
        let now = native_engine::simulation::clock::deadline(self.player_ticks);
        let sample = self.interaction.sample_due(now);
        let sight = self.interaction.sample_sight(sample, inventory, || {
            let look = self.look();
            TurnInput::looking(look.yaw, look.pitch).sight(
                &self.player,
                &self.life,
                self.interaction_aim.shoulder(),
                held,
                scene.geometry(),
            )
        });
        if let Some(view) = sight.filter(|_| sample).map(|s| s.view) {
            self.interaction.hovered =
                scene.select(&self.player, view, self.dashboard.candidates(view.eye));
            self.interaction.sampled = Some(now);
        }
        self.interaction.focus = self
            .interaction
            .hovered
            .and_then(|candidate| match candidate {
                Candidate::Ladder(_) if inventory => None,
                Candidate::Ladder(h) => Some(Choice::Ladder(
                    scene
                        .reach()
                        .approach(&self.player, h.hit, sight?.personal.eye)?
                        .index,
                )),
                Candidate::Item { id } => Some(Choice::Item {
                    item: self.dashboard.ground_item(id)?,
                }),
            });
    }

    pub(crate) fn focus_hint(&self, view: Option<View>) -> Option<Hint> {
        if self.resized || self.dashboard.open() || self.menu.is_open() {
            return None;
        }
        let view = view?;
        let size = self.renderer.as_ref()?.dimensions();
        match (self.interaction.focus?, self.interaction.hovered?) {
            (Choice::Ladder(_), Candidate::Ladder(h)) => {
                Hint::project(self.args.interact_key.climb_label(), h.center, view, size)
            }
            (Choice::Item { item, .. }, Candidate::Item { id, .. }) if item.id == id => {
                let body = self.dashboard.drop_body(id)?;
                let mut hint =
                    Hint::project(self.args.interact_key.pickup(), body.pivot, view, size)?;
                hint.item = Some(item);
                Some(hint)
            }
            _ => None,
        }
    }

    pub(crate) fn activate_focus(
        &mut self,
        input: TurnInput,
        actions: TurnActions,
        held: Option<native_engine::camera::Shoulder>,
    ) -> bool {
        let enabled = self.interaction_enabled();
        let Some(focus) = self.interaction.take_at_tick(enabled, actions) else {
            return false;
        };
        let (Some(terrain), Some(triangles)) = (&self.terrain, &self.triangle_scene) else {
            return false;
        };
        let scene = Scene {
            ladders: &self.ladders,
            boxes: &self.world.obstacles,
            terrain,
            triangles,
        };
        let controls = input.aiming(
            &self.life,
            self.interaction_aim.shoulder(),
            held,
            scene.geometry(),
        );
        let index = match focus {
            Choice::Ladder(index) => index,
            Choice::Item { item, .. } => {
                self.interaction.cancel();
                // Recast against the current scene. A stored item identity
                // cannot fall through to a newly uncovered item or ladder.
                self.dashboard.pick_at_tick(
                    item,
                    native_engine::simulation::ItemView::aimed(
                        &self.player,
                        controls,
                        scene.ladders,
                        scene.geometry(),
                    ),
                );
                return false;
            }
        };
        let Some(yaw) = controls.enter_ladder(
            &mut self.player,
            index,
            &scene.reach(),
            self.dashboard.item_session(),
        ) else {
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
    pub(super) fn view(eye: Vec3, dir: Vec3, third: bool) -> InteractionRay {
        InteractionRay {
            eye,
            direction: dir,
            third_person: third,
        }
    }
    fn visual(eye: Vec3, dir: Vec3, third: bool) -> View {
        View {
            eye,
            direction: dir,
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
    fn a_hint_on_a_nearly_vertical_ray_stays_centred_far_from_the_origin() {
        for x in [-3000., 0., 3000.] {
            for pitch in [-1.569_f32, 1.569] {
                for degrees in [3.8_f32, 4.] {
                    let yaw = degrees.to_radians();
                    let eye = Vec3::new(x, 1.75, x);
                    let forward = Vec3::new(
                        yaw.sin() * pitch.cos(),
                        pitch.sin(),
                        -yaw.cos() * pitch.cos(),
                    );
                    let camera = visual(eye, forward, false);
                    let hint = Hint::project(
                        Binding::F.climb_label(),
                        eye + forward * 2.5,
                        camera,
                        [1920, 1080],
                    )
                    .unwrap();
                    for (actual, expected) in hint.center_px.into_iter().zip([960., 540.]) {
                        assert!(
                            (actual - expected).abs() < 0.25,
                            "{x} {pitch} {yaw} {actual} vs {expected}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn prompt_follows_world_center_on_every_frame_with_both_cameras() {
        let center = Vec3::new(0., 2., 0.);
        let label = Label {
            id: "open",
            text: "Open [F]",
        };
        for third in [false, true] {
            for size in [[1280, 720], [3440, 1440], [1281, 721]] {
                let [w, h] = size.map(|n| n as f32);
                let eye = Vec3::new(0., 2., 3.);
                let centered = visual(eye, -Vec3::Z, third);
                let project = |v| Hint::project(label, center, v, size).unwrap();
                let origin = project(centered);
                assert_eq!(origin.label, label);
                assert_eq!(origin.center_px, [w / 2., h / 2.]);
                let pan = visual(eye, Vec3::new(0.1, 0., -1.), third);
                assert!(project(pan).center_px[0] < w / 2.);
                let tilt = visual(eye, Vec3::new(0., 0.1, -1.), third);
                assert!(project(tilt).center_px[1] > h / 2.);
                let mut rolled = centered;
                rolled.up = Vec3::X;
                rolled.eye.x = 0.3;
                rolled.target.x = 0.3;
                assert!(project(rolled).center_px[1] > h / 2.);
            }
        }
        let v = visual(Vec3::new(0., 2., 3.), -Vec3::Z, false);
        assert!(Hint::project(label, center, v, [0, 720]).is_none());
        assert!(Hint::project(label, center, visual(v.eye, Vec3::Z, true), [800, 600]).is_none());
    }
    #[test]
    fn sample_excludes_buried_part_and_ignores_offset_pivot_and_aim_height() {
        let (terrain, triangles, _) = setup();
        let ladders = [LadderVolume::new(
            [0., -0.5, 0.],
            [0., 1., 0.],
            [0.575, 0.075, 3.],
            [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
        )
        .unwrap()];
        let scene = Scene {
            ladders: &ladders,
            boxes: &[],
            triangles: &triangles,
            terrain: &terrain,
        };
        for z in [-3., 3.] {
            let player = Player::spawn([0., 0., z]);
            let eye = Vec3::new(0., 1.6, z);
            for aim in [Vec3::new(0.3, 0.5, 0.), Vec3::new(-0.2, 3., 0.)] {
                let sample = scene.sample(&player, view(eye, aim - eye, false)).unwrap();
                assert!(
                    sample.center.distance(Vec3::new(0., 2., 0.)) < 0.002,
                    "{:?}",
                    sample.center
                );
            }
        }
    }
    #[test]
    fn rotated_object_uses_its_own_span_between_floor_and_ceiling() {
        let target = Target::from_box(
            [3., 4., 5.],
            [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]],
            [3., 1., 0.5],
        );
        for y in [3., 4., 5.] {
            let point = Vec3::new(4., y, 4.7);
            assert_eq!(
                target.exposed_center(point, Vec3::X, |_, _, distance| distance),
                Vec3::new(3., 4., 5.)
            );
            let center = target.exposed_center(point, Vec3::X, |origin, dir, distance| {
                assert_eq!(origin, Vec3::new(4., y, 5.));
                distance.min(if dir.y > 0. { 6. - y } else { y - 2.5 })
            });
            assert_eq!(center, Vec3::new(3., (6. + 2.5) * 0.5, 5.));
        }
    }
    pub(super) fn setup() -> (HeightField, StaticTriangleScene, [LadderVolume; 1]) {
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
    fn focus_refresh_is_driven_by_fixed_ticks_across_present_rates() {
        use native_engine::simulation::clock::deadline;
        for chunk in [1, 2, 4, 30] {
            let mut interaction = Interaction::default();
            let mut updates = vec![];
            for frame in (1..=30).step_by(chunk) {
                for t in frame..frame + chunk as u64 {
                    let at = deadline(t);
                    if interaction.sample_due(at) {
                        updates.push(t);
                        interaction.sampled = Some(at);
                    }
                }
            }
            assert_eq!(updates, [1, 8, 15, 22, 29]);
        }
    }

    #[test]
    fn sampled_focus_uses_strict_interval_and_focus_loss_cancels_the_press() {
        let start = Duration::ZERO;
        let mut i = Interaction {
            sampled: Some(start),
            ..Default::default()
        };
        assert!(!i.sample_due(start + Duration::from_millis(100)));
        assert!(i.sample_due(start + Duration::from_millis(100) + Duration::from_nanos(1)));
        i.focus = Some(Choice::Ladder(0));
        i.key_at(true, Duration::ZERO);
        i.set_focused(false);
        i.key_at(false, Duration::ZERO);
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
    fn pickup_targets_the_release_only_and_respects_salvage_and_cancel() {
        let start = Duration::ZERO;
        let choice = Choice::Item {
            item: Item {
                id: 8,
                kind: 2,
                quality: 48,
                water: Default::default(),
                fill_percent: 36,
                place: None,
            },
        };
        let mut i = Interaction::default();
        for (elapsed, expected) in [(999, true), (1000, true), (1001, false)] {
            i.key_at(true, start);
            i.key_at(true, start + Duration::from_millis(750));
            i.focus = Some(choice);
            i.key_at(false, start + Duration::from_millis(elapsed));
            assert_eq!(
                matches!(
                    i.pending.take(),
                    Some(Choice::Item {
                        item: Item { id: 8, .. },
                        ..
                    })
                ),
                expected
            );
            i.key_at(false, start + Duration::from_millis(elapsed));
            assert!(i.pending.is_none());
            i.cancel();
        }
        i.focus = Some(choice);
        i.key_at(true, start);
        i.set_focused(false);
        i.cancel();
        i.key_at(true, start);
        i.set_focused(true);
        i.focus = Some(choice);
        i.key_at(false, start);
        assert!(i.pending.is_none());
        assert_eq!(Binding::P.pickup().text, "P");
        assert_eq!(Binding::F.pickup().text, "F");
    }

    #[test]
    fn cancel_drops_the_pending_press_and_rebinding_changes_the_hint() {
        let mut i = Interaction {
            focus: Some(Choice::Ladder(0)),
            ..Default::default()
        };
        i.key_at(true, Duration::ZERO);
        assert!(i.pending.is_none());
        // While F is held, the player can point at a different section.
        let Some(Choice::Ladder(current)) = i.focus.as_mut() else {
            panic!()
        };
        *current = 1;
        i.key_at(false, Duration::ZERO);
        assert!(matches!(i.pending, Some(Choice::Ladder(1))));
        i.cancel();
        i.key_at(true, Duration::ZERO);
        i.cancel_press();
        i.key_at(false, Duration::ZERO);
        assert!(i.focus.is_none() && i.pending.is_none());
        assert_eq!(Binding::default().key(), KeyCode::KeyF);
        assert_eq!(Binding::P.key(), KeyCode::KeyP);
        assert_eq!(Binding::P.climb_label().text, "Climb [P]");
    }
}
