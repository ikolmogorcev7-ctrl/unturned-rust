//! The scene ray selects the nearest eligible collider. Recast on release
//! before the inventory commits anything. No render-side ownership changes.
use super::*;
use native_engine::{ground::Body, inventory::ItemId};

impl Scene<'_> {
    pub(super) fn select<'a>(
        &self,
        player: &Player,
        view: InteractionRay,
        drops: impl Iterator<Item = &'a Body>,
    ) -> Option<Candidate> {
        let ladder = self.sample(player, view);
        if let Some(id) = view.item(drops, ladder.map(|l| l.hit.distance), |from, to| {
            self.clear(from, to, RAY_RADIUS)
        }) {
            return Some(Candidate::Item { id });
        }
        ladder.map(Candidate::Ladder)
    }

    /// The drop starts half a metre in front of the player. Clamp its path
    /// before a wall, then find its initial anchor. Contact is solved separately.
    pub(super) fn settle(&self, feet: Vec3, offset: Vec3, radius: f32) -> Vec3 {
        native_engine::ground::DropWorld {
            boxes: self.boxes,
            triangles: Some(self.triangles),
            terrain: Some(self.terrain),
        }
        .settle(feet, offset, radius)
    }
}

impl App {
    pub(crate) fn sync_drops(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let (Some(terrain), Some(triangles)) = (&self.terrain, &self.triangle_scene) else {
            return Ok(());
        };
        let scene = Scene {
            terrain,
            triangles,
            boxes: &self.world.obstacles,
            ladders: &self.ladders,
        };
        let feet = Vec3::from_array(self.player.position);
        self.dashboard.sync_ground(
            feet,
            feet + Vec3::Y * self.player.eye_height(),
            self.yaw,
            self.player.is_climbing(),
            |from, to, r| scene.settle(from, to, r),
            |from, to| scene.clear(from, to, RAY_RADIUS),
        )
    }
}

impl Binding {
    pub(super) fn pickup(self) -> Label {
        Label {
            id: "pickup",
            text: match self {
                Self::F => "F",
                Self::P => "P",
            },
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Candidate {
    Ladder(Hover),
    Item { id: ItemId },
}

#[cfg(test)]
mod tests {
    use super::super::tests::{setup, view};
    use super::*;
    use glam::Quat;
    use native_engine::ground::Shape;

    // Aim along -Z at y=1.5. Keep the near face exactly representable so
    // the range tests distinguish a collider hit from a centre-distance test.
    fn item(id: ItemId, front_z: f32) -> Body {
        Shape {
            half: Vec3::splat(0.125),
            orientation: Quat::IDENTITY,
            center: Vec3::Y * 0.125,
            pivot: Vec3::ZERO,
            height: 0.125,
        }
        .at(id, Vec3::new(0., 1.375, front_z - 0.125), 0.)
    }

    #[test]
    fn nearest_visible_item_competes_with_the_ladder_in_both_orders() {
        let (terrain, triangles, ladders) = setup();
        let scene = Scene {
            terrain: &terrain,
            triangles: &triangles,
            ladders: &ladders,
            boxes: &[],
        };
        let player = Player::spawn([0., 0., 3.]);
        let camera = view(Vec3::new(0., 1.5, 3.), -Vec3::Z, false);
        let behind = item(1, -0.5);
        let front = item(2, 0.5);
        let nearest = item(3, 1.);
        assert!(matches!(
            scene.select(&player, camera, [behind].iter()),
            Some(Candidate::Ladder(_))
        ));
        let mut current = player.clone();
        let entry = scene.entry(&player, camera).unwrap();
        let before = current.position;
        assert!(
            scene
                .reach()
                .activate(&mut current, camera, entry.index, 0., [front].iter())
                .is_none()
        );
        assert_eq!(current.position, before);
        assert!(
            scene
                .reach()
                .activate(&mut current, camera, entry.index, 0., [behind].iter())
                .is_some()
        );
        for drops in [[behind, front, nearest], [nearest, front, behind]] {
            assert!(matches!(
                scene.select(&player, camera, drops.iter()),
                Some(Candidate::Item { id: 3, .. })
            ));
        }
    }

    #[test]
    fn camera_reaches_the_item_face_at_four_or_six_metres_inclusive() {
        let (terrain, triangles, _) = setup();
        let scene = Scene {
            terrain: &terrain,
            triangles: &triangles,
            ladders: &[],
            boxes: &[],
        };
        let player = Player::spawn([0., 0., 3.]);
        for (third, eye_z) in [(false, 3.), (true, 5.)] {
            let camera = view(Vec3::new(0., 1.5, eye_z), -Vec3::Z, third);
            assert!(matches!(
                scene.select(&player, camera, [item(7, -1.)].iter()),
                Some(Candidate::Item { id: 7, .. })
            ));
            assert!(
                scene
                    .select(&player, camera, [item(7, -1.01)].iter())
                    .is_none()
            );
        }
    }

    #[test]
    fn walls_occlude_items_and_ladders_but_leave_nearer_items_selectable() {
        let (terrain, empty, ladders) = setup();
        let wall = [Aabb {
            min: [-1., 0., 2.],
            max: [1., 3., 2.01],
        }];
        let mesh =
            StaticTriangleScene::new(vec![[[-1., 0., 2.], [1., 0., 2.], [0., 4., 2.]]]).unwrap();
        let player = Player::spawn([0., 0., 3.]);
        let camera = view(Vec3::new(0., 1.5, 3.), -Vec3::Z, false);
        for (boxes, triangles) in [(wall.as_slice(), &empty), (&[][..], &mesh)] {
            let scene = Scene {
                terrain: &terrain,
                triangles,
                ladders: &ladders,
                boxes: &boxes,
            };
            assert!(
                scene
                    .select(&player, camera, [item(1, 1.)].iter())
                    .is_none()
            );
            assert!(matches!(
                scene.select(&player, camera, [item(1, 1.), item(2, 2.5)].iter()),
                Some(Candidate::Item { id: 2, .. })
            ));
        }
    }

    #[test]
    fn drop_rests_on_the_highest_support_and_stops_before_a_wall() {
        let (terrain, triangles, _) = setup();
        let floor = Scene {
            terrain: &terrain,
            triangles: &triangles,
            ladders: &[],
            boxes: &[],
        };
        let offset = Vec3::X * 0.5;
        let ground = floor.settle(Vec3::ZERO, offset, 0.125);
        assert!(ground.distance(offset) < 0.001, "{ground:?}");
        let shelf = Scene {
            boxes: &[Aabb {
                min: [0.2, 0.2, -1.],
                max: [0.8, 0.6, 1.],
            }],
            ..floor
        };
        let top = shelf.settle(Vec3::ZERO, offset, 0.125);
        assert!(top.distance(Vec3::new(0.5, 0.6, 0.)) < 0.001, "{top:?}");
        let wall = Scene {
            boxes: &[Aabb {
                min: [0.4, 0., -1.],
                max: [0.45, 2., 1.],
            }],
            ..floor
        };
        let blocked = wall.settle(Vec3::ZERO, offset, 0.125);
        assert!((0.27..=0.275).contains(&blocked.x), "{blocked:?}");
        assert!(blocked.y.abs() < 0.001 && blocked.z.abs() < 0.001);
    }
}
