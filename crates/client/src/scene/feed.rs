//! The fixed-step side publishes after catch-up. Redraws continue to use
//! the last complete geometry without borrowing the live World.
use super::{BodyInstance, SceneGeometry, World, storage_bytes};
use native_host::exchange::{Publisher, double_buffer};

#[derive(Default)]
pub(crate) struct Snapshot {
    pub(super) bodies: Vec<BodyInstance>,
    pub(super) obstacles: native_engine::Obstacles,
}

impl Snapshot {
    pub(super) fn fill(&mut self, world: &World) {
        self.obstacles.clone_from(&world.obstacles);
        self.bodies.clear();
        for (i, body) in world.bodies.iter().enumerate() {
            let tint = if i % 3 == 0 {
                [0.55, 0.65, 0.30]
            } else {
                [0.62, 0.40, 0.22]
            };
            self.bodies.push(BodyInstance {
                origin: body.position,
                tint,
            });
        }
    }
}

pub(crate) struct Feed(Option<Publisher<Snapshot>>);
impl Feed {
    pub(crate) fn new(geometry: &mut SceneGeometry, world: &World) -> Result<Self, &'static str> {
        if geometry.imported {
            if !world.bodies.is_empty() {
                return Err("Imported preview does not accept demo bodies");
            }
            return Ok(Self(None));
        }
        let (send, read) = double_buffer(Snapshot::default());
        geometry.read = Some(read);
        let mut feed = Self(Some(send));
        feed.publish(world)?;
        Ok(feed)
    }

    pub(crate) fn publish(&mut self, world: &World) -> Result<(), &'static str> {
        if let Some(send) = &mut self.0 {
            storage_bytes(world.bodies.len(), world.obstacles.len())?;
            // A concurrent reader may be in the middle of swapping. The next
            // tick supersedes this snapshot. Neither side waits on the other.
            send.replace(|slot| slot.fill(world));
        }
        Ok(())
    }
}

impl SceneGeometry {
    pub(crate) fn receive(&mut self) {
        if let Some(read) = &mut self.read
            && read.swap(&mut self.front)
        {
            self.update_static();
            self.dynamic_builds += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{hint::black_box, time::Instant};

    #[test]
    fn only_latest_committed_geometry_is_visible_and_repeated_draws_reuse_it() {
        let mut world = World::demo(7, 1024);
        let mut frame = SceneGeometry::default();
        let mut feed = Feed::new(&mut frame, &world).unwrap();
        frame.receive();
        let initial = frame.body_instances().as_ptr();
        let mut oracle = SceneGeometry::default();
        for tick in 1..=16 {
            world.bodies[0].position[0] = tick as f32;
            feed.publish(&world).unwrap();
        }
        let mut invalid = world.clone();
        let body = invalid.bodies[0].clone();
        invalid.bodies.resize(360_000, body);
        assert!(feed.publish(&invalid).is_err());
        oracle.update(&world).unwrap();
        world.bodies[0].position[0] = 40.;
        frame.receive();
        assert_ne!(frame.body_instances().as_ptr(), initial);
        assert_eq!(frame.body_instances(), oracle.body_instances());
        for _ in 0..100 {
            frame.receive();
        }
        assert_eq!(frame.dynamic_builds, 2);
        assert_eq!(frame.static_builds, 1);
        feed.publish(&world).unwrap();
        frame.receive();
        assert_eq!(frame.body_instances().as_ptr(), initial);
        assert_eq!(frame.body_instances()[0].origin[0], 40.);
    }
    #[test]
    #[ignore = "manual CPU comparison of publication and repeated geometry preparation"]
    fn measure_publication() {
        for n in [64, 4096] {
            let mut world = World::demo(7, n);
            let mut frame = SceneGeometry::default();
            let mut feed = Feed::new(&mut frame, &world).unwrap();
            let mut direct = SceneGeometry::default();
            for reads in [1, 3] {
                let mut samples = [Vec::new(), Vec::new()];
                for t in 0..205 {
                    world.bodies[0].position[0] = t as f32;
                    for mode in [t % 2, 1 - t % 2] {
                        let start = Instant::now();
                        if mode == 1 {
                            feed.publish(black_box(&world)).unwrap();
                        }
                        for _ in 0..reads {
                            if mode == 0 {
                                direct.update(black_box(&world)).unwrap();
                                black_box(direct.body_instances());
                            } else {
                                frame.receive();
                                black_box(frame.body_instances());
                            }
                        }
                        if t >= 5 {
                            samples[mode].push(start.elapsed().as_nanos());
                        }
                    }
                    assert_eq!(direct.body_instances(), frame.body_instances());
                }
                println!(
                    "objects={n} reads={reads} direct vs exchange [p50,p95,p99] ns {:?}",
                    samples.map(|mut times| {
                        times.sort_unstable();
                        [times[99], times[189], times[197]]
                    })
                );
            }
        }
    }
}
