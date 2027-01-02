//! Input capabilities follow the camera actually used by the window.
use crate::{Args, camera::third::Follow};
use native_engine::camera::Shoulder;

pub(crate) enum CameraInput {
    Player(Follow),
    Eyes,
    Observer,
}

impl CameraInput {
    pub fn new(args: &Args) -> Self {
        match args.player_view {
            Some(start) => Self::Player(Follow::new(start)),
            None if args.character_observer.is_some() => Self::Observer,
            None => Self::Eyes,
        }
    }

    pub fn follow(&self) -> Option<&Follow> {
        if let Self::Player(aim) = self {
            Some(aim)
        } else {
            None
        }
    }

    pub fn shoulder(&self) -> Option<Shoulder> {
        self.follow()?.shoulder()
    }

    pub fn can_focus(&self) -> bool {
        !matches!(self, Self::Observer)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{KeyCode, LadderVolume, Player, Scene, TurnInput, tests::setup};
    use super::*;
    use crate::camera::third::Start;
    use clap::Parser;

    fn enters(args: &Args, key: KeyCode, x: f32) -> bool {
        let mut camera = CameraInput::new(args);
        if !camera.can_focus() {
            return false;
        }
        if let CameraInput::Player(ref mut aim) = camera {
            aim.press(key);
        }
        let held = camera.follow().and(match key {
            KeyCode::KeyQ => Some(Shoulder::Left),
            KeyCode::KeyE => Some(Shoulder::Right),
            _ => None,
        });
        let (terrain, triangles, _) = setup();
        let base = [x, 2., -2.];
        let ladders = [LadderVolume::new(
            base,
            base,
            [0.575, 0.075, 2.],
            [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
        )
        .unwrap()];
        let scene = Scene {
            terrain: &terrain,
            triangles: &triangles,
            ladders: &ladders,
            boxes: &[],
        };
        let life = Default::default();
        let mut player = Player::spawn_on_terrain([0.; 3], &terrain);
        let turn = TurnInput::looking(0., 0.);
        let sight = turn.sight(&player, &life, camera.shoulder(), held, scene.geometry());
        let Some(hit) = scene.hover(&player, sight.view) else {
            return false;
        };
        let Some(entry) = scene.reach().approach(&player, hit, sight.personal.eye) else {
            return false;
        };
        turn.aiming(&life, camera.shoulder(), held, scene.geometry())
            .enter_ladder(&mut player, entry.index, &scene.reach(), None)
            .is_some()
    }

    #[test]
    fn plain_scene_cannot_move_a_ladder_ray_without_a_visible_camera_change() {
        let mut args = Args::try_parse_from(["client", "--scene", "flat.json"]).unwrap();
        let outcomes = [
            (KeyCode::KeyH, 0.928),
            (KeyCode::KeyE, 0.599),
            (KeyCode::KeyQ, -0.599),
        ]
        .map(|(key, x)| {
            args.player_view = Some(Start::First);
            assert!(enters(&args, key, x), "{key:?} player");
            args.player_view = None;
            (enters(&args, key, x), enters(&args, key, 0.))
        });
        assert_eq!(
            outcomes,
            [(false, true); 3],
            "H, E and Q: offset and centred"
        );
    }

    #[test]
    fn fixed_observer_cannot_use_an_invisible_player_ray() {
        let mut args = Args::try_parse_from(["client", "--scene", "flat.json"]).unwrap();
        assert!(enters(&args, KeyCode::KeyF, 0.));
        args.character_observer = Some("10,1,10,10,1,9".parse().unwrap());
        assert!(!enters(&args, KeyCode::KeyF, 0.));
    }
}
