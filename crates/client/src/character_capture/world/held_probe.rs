//! Compare the actual posed buffers against a separate, offline hierarchy walk.
use super::*;

impl Preview {
    /// Sample the actual skin and equipped mesh on both tracks at one base
    /// cycle phase. Includes their joint transforms, not just clip numbers.
    pub(crate) fn held_vertices(&mut self, tick: u64) -> [Vec<[f32; 3]>; 2] {
        [false, true].map(|first| {
            let hands = if first {
                self.first_track.as_ref()
            } else {
                None
            };
            self.ground
                .as_ref()
                .unwrap()
                .sample(&mut self.mesh, self.controls.as_ref(), hands, tick, 1.)
                .unwrap();
            self.sample_held_parts().unwrap();
            let mut out = self.mesh.positions().unwrap().to_vec();
            let gear = &self.outfit.as_ref().unwrap().gear;
            assert!(gear.held_ready());
            let start = out.len() + gear.hand_offset();
            self.outfit
                .as_ref()
                .unwrap()
                .gear
                .sample(&self.mesh, first, &mut out)
                .unwrap();
            assert!(out[start..].iter().any(|v| *v != [0.; 3]));
            out
        })
    }

    pub(crate) fn arm_weight_at(&self, tick: u64) -> f32 {
        self.controls
            .as_ref()
            .unwrap()
            .layer
            .arm_weight(tick, 1.)
            .unwrap()
            .1
    }

    pub(crate) fn check_held_frame(&self, held: Option<(u32, u16)>) -> bool {
        let gear = &self.outfit.as_ref().unwrap().gear;
        assert_eq!(gear.active.held, held);
        assert!(gear.held_error().is_none(), "{:?}", gear.held_error());
        assert_eq!(
            gear.draw_slot().is_some(),
            held.is_some() && gear.held_ready()
        );
        gear.held_ready()
    }
    /// The harness compares a particular tick against a recorded pose. Disk
    /// completion must not advance that tick or perturb the emitter clock.
    pub(crate) fn wait_for_held_probe(&mut self) {
        let gear = &mut self.outfit.as_mut().unwrap().gear;
        let start = std::time::Instant::now();
        while !gear.poll_held_for_test() {
            assert!(
                gear.held_error().is_none(),
                "held loader: {:?}",
                gear.held_error()
            );
            assert!(
                start.elapsed() < std::time::Duration::from_secs(60),
                "timed out loading a held model"
            );
            std::thread::yield_now();
        }
    }

    pub(crate) fn check_can_pose(&self, reference: &[u8], frame: usize, time: f32) -> f32 {
        assert_eq!(self.mesh.overlay_phase().unwrap().1, time);
        let gear = &self.outfit.as_ref().unwrap().gear;
        let offset = gear.hand_offset();
        let mut hands = Vec::new();
        let mut body = Vec::new();
        let mut portrait = Vec::new();
        gear.sample(&self.mesh, true, &mut hands).unwrap();
        gear.sample(&self.mesh, false, &mut body).unwrap();
        let mut hits = Vec::new();
        gear.inspect(&self.mesh, &mut portrait, &mut hits).unwrap();
        let visible = &portrait.iter().find(|p| p.0 == 13).unwrap().1.vertices;
        assert_eq!(visible.len(), 234);
        if !hits.is_empty() {
            hits[8].assert_shell(&visible[..61]);
        }
        assert_eq!(&hands[offset..offset + 234], visible);
        assert_eq!(&body[offset..offset + 234], visible);
        let joint = self.mesh.joint_in_mesh(29).unwrap();
        let scale = self.mesh.attachment_scale(29).unwrap();
        let start = frame * 234 * 12;
        let mut peak = 0f32;
        for (xyz, v) in reference[start..start + 234 * 12]
            .as_chunks::<12>()
            .0
            .iter()
            .zip(visible)
        {
            let local = std::array::from_fn(|i| {
                f32::from_le_bytes(xyz[i * 4..i * 4 + 4].try_into().unwrap()) * scale[i]
            });
            let expected = joint.transform_point(local).unwrap();
            for i in 0..3 {
                peak = peak.max((expected[i] - v[i]).abs());
            }
        }
        assert!(peak < 0.00001, "frame {frame}, deviation {peak}");
        peak
    }

    /// Exercise the actual loadout, hand and portrait samplers without a window.
    pub(crate) fn check_equipment_switches(&mut self) {
        use crate::character_capture::equipment::Loadout;
        // The plan takes ownership of the lengths during installation.
        let sizes = self.outfit.as_ref().unwrap().gear.sizes.clone();
        let (plan, _) =
            build_outfitted_plan(&mut self.mesh, self.light.is_some(), self.outfit.as_mut())
                .unwrap();
        let handle = CharacterHandle::installed(plan.clone());
        let outfit = self.outfit.as_ref().unwrap();
        let gear = &outfit.gear;
        let upload = outfit.upload.as_ref().unwrap();
        let mut unique = std::collections::BTreeMap::new();
        for (i, model) in gear.models.iter().enumerate() {
            let slot = gear.draw_slots[i];
            if upload.table_bytes == 0 {
                assert_eq!(i, slot)
            }
            assert!(slot < sizes.len());
            assert!(model.kind > 0);
            let size = model.size();
            assert_eq!(sizes[slot], size);
            assert_eq!(*unique.entry(slot).or_insert(size[0]), size[0]);
        }
        assert_eq!(unique.len(), sizes.len());
        let all: usize = unique.values().sum();
        let max = gear.models.iter().map(|m| m.size()[0]).max().unwrap();
        let base =
            self.mesh.positions().unwrap().len() + outfit.parts.iter().map(Vec::len).sum::<usize>();
        let tail = base + gear.hand_offset();
        assert_eq!(gear.pose_vertices(), gear.hand_offset() + max);
        assert!(all > max);
        let stride = if upload.table_bytes == 0 { 8 } else { 16 };
        assert_eq!(upload.uv.len(), upload.table_bytes + (tail + all) * stride);
        let mut allocation = None;
        let mut display = Vec::new();
        let mut hits = Vec::new();
        let mut hit_alloc = None;
        let mut tick = 0;
        let every = gear.models.iter().map(|m| m.kind).collect::<Vec<_>>();
        let mut scratch = None;
        for held in [
            None,
            Some((1, 13)),
            Some((2, 95)),
            Some((3, 363)),
            Some((4, 97)),
            Some((5, 97)),
            None,
            Some((1, 13)),
            None,
        ]
        .into_iter()
        .chain(
            every
                .into_iter()
                .enumerate()
                .map(|(i, k)| Some((100 + i as u32, k))),
        ) {
            tick += 90;
            let loadout = Loadout {
                held,
                weapons: [Some((4, 97)), Some((5, 97))],
            };
            assert!(self.set_loadout(loadout, tick, false).unwrap());
            self.wait_for_held_probe();
            self.sample_pose(tick, 1.).unwrap();
            let outfit = self.outfit.as_mut().unwrap();
            let slot = outfit.gear.selected;
            let draw = outfit.gear.draw_slot();
            for (i, m) in outfit.gear.models.iter().enumerate() {
                if m.shape.indices.is_empty() {
                    if Some(i) == slot {
                        assert_eq!(m.shape.vertices.len(), m.size()[0]);
                        let ptr = m.shape.vertices.as_ptr();
                        assert_eq!(*scratch.get_or_insert(ptr), ptr);
                    } else {
                        assert_eq!(m.shape.vertices.capacity(), 0);
                    }
                }
            }
            assert_eq!(slot.map(|s| outfit.gear.models[s].kind), held.map(|p| p.1));
            outfit
                .gear
                .inspect(&self.mesh, &mut display, &mut hits)
                .unwrap();
            if !hits.is_empty() {
                assert_eq!(hits.len(), 8 + display.len());
                assert_eq!(*hit_alloc.get_or_insert(hits.as_ptr()), hits.as_ptr());
            }
            // The sweep includes a third copy of the holstered weapon.
            // Only a matching instance leaves its slot.
            let stowed = loadout.weapons.iter().filter(|w| **w != held).count();
            assert_eq!(display.len(), stowed + usize::from(held.is_some()));
            assert!(
                display[usize::from(held.is_some())..]
                    .iter()
                    .all(|(k, _)| *k == 97)
            );
            for hands in [true, false] {
                let pose = outfit.pose(&self.mesh, hands).unwrap();
                assert_eq!(pose.len(), tail + max);
                assert_eq!(*allocation.get_or_insert(pose.as_ptr()), pose.as_ptr());
                assert_eq!(pose[base..tail].iter().all(|p| *p == [0.; 3]), hands);
                let mut end = tail;
                if let Some((_, kind)) = held {
                    assert_eq!(display[0].0, kind);
                    let visible = &display[0].1.vertices;
                    end += visible.len();
                    assert_eq!(&pose[tail..end], visible.as_slice());
                }
                assert!(pose[end..].iter().all(|p| *p == [0.; 3]));
                let positions = [pose];
                let frame = handle
                    .frame(
                        self.mesh.revision().unwrap(),
                        &positions,
                        &[Affine::IDENTITY],
                    )
                    .unwrap()
                    .with_held(draw)
                    .unwrap();
                if hands {
                    frame
                        .with_viewmodel(
                            glam::Mat4::IDENTITY,
                            self.viewmodel.as_ref().unwrap().indices,
                        )
                        .unwrap();
                }
            }
        }
        eprintln!("equipment position vertices {tail}+{max}, previously {tail}+{all}");
    }
}

impl Preview {
    pub(crate) fn light_probe_models(&mut self) -> Vec<u16> {
        self.light = Some("0,0,1,0.25".parse().unwrap());
        self.outfit
            .as_ref()
            .unwrap()
            .gear
            .models
            .iter()
            .map(|m| m.kind)
            .collect()
    }

    /// Isolate the actual hand range against the clear color. The normal
    /// pose sampler, index order, UV stream and descriptor bindings are live.
    pub(crate) fn draw_held_probe(
        &mut self,
        r: &mut Renderer,
        id: Option<u16>,
        i: usize,
        dir: &std::path::Path,
        hands: bool,
    ) {
        use crate::character_capture::equipment::Loadout;
        let tick = 100 * i as u64;
        let loadout = Loadout {
            held: id.map(|v| (i as u32 + 1, v)),
            ..Default::default()
        };
        assert!(self.set_loadout(loadout, tick, false).unwrap());
        self.wait_for_held_probe();
        self.sample_pose(tick + 60, 1.).unwrap();
        let outfit = self.outfit.as_mut().unwrap();
        let slot = outfit.gear.draw_slot();
        let offset = self.mesh.positions().unwrap().len()
            + outfit.parts.iter().map(Vec::len).sum::<usize>()
            + outfit.gear.hand_offset();
        let count = outfit
            .gear
            .selected
            .map_or(0, |idx| outfit.gear.models[idx].size()[0]);
        let origin = outfit.face_origin;
        let mut xyz = outfit.pose(&self.mesh, hands).unwrap().to_vec();
        xyz[..offset].fill([0.; 3]);
        let obj = &mut xyz[offset..offset + count];
        if id.is_some() {
            assert!(count >= 3 && slot.is_some());
            let mut lo = Vec3::splat(f32::MAX);
            let mut hi = Vec3::splat(f32::MIN);
            for &p in obj.iter() {
                lo = lo.min(p.into());
                hi = hi.max(p.into())
            }
            let scale = 1.7 / (hi - lo).max_element();
            for p in obj.iter_mut() {
                let v = (Vec3::from(*p) - (hi + lo) * 0.5) * scale;
                *p = if hands {
                    [v.x * 2. / 3., -v.y, 0.5 - v.z * 0.5]
                } else {
                    v.to_array()
                };
            }
        }
        if hands {
            let bytes: Vec<_> = obj.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
            std::fs::write(dir.join(format!("xyz-{i}.bin")), bytes).unwrap();
        }
        let streams = [xyz.as_slice()];
        let handle = self.handle.as_ref().unwrap();
        // Keep the third-person geometry, texture, pose and lighting fixed.
        // Removing the body normals must leave every item pixel unchanged.
        let empty = vec![[0i8; 4]; if hands { 0 } else { self.mesh.normals().len() }];
        for reference in [false, true].into_iter().take(if hands { 1 } else { 2 }) {
            let mut frame = handle
                .frame(self.mesh.revision().unwrap(), &streams, &[Affine::IDENTITY])
                .unwrap()
                .with_held(slot)
                .unwrap()
                .with_outfit_page(0, origin, 0)
                .unwrap();
            if hands {
                frame = frame.with_viewmodel(glam::Mat4::IDENTITY, 3).unwrap();
            }
            if let Some(light) = self.light {
                frame = frame
                    .with_surface_light(light.for_yaw(0.).unwrap())
                    .unwrap()
                    .with_normals(if reference {
                        &empty
                    } else {
                        self.mesh.normals()
                    })
                    .unwrap()
            }
            let name = if reference { "reference" } else { "item" };
            let path = dir.join(format!("{name}-{i}.png"));
            let result = r
                .draw_with_character(None, Vec3::new(0., 0., 3.), Vec3::ZERO, Some(&path), &frame)
                .unwrap();
            assert!(result.presented && !result.needs_recreate);
            r.finish_character().unwrap();
        }
    }
}

impl Preview {
    pub(crate) fn check_steam_pose(&mut self, tick: u64, in_hand: bool) -> [usize; 2] {
        let extent = [1440, 810];
        let first = self
            .viewmodel
            .as_ref()
            .unwrap()
            .projection(&self.mesh, extent)
            .unwrap();
        let third = crate::renderer::validate_player_camera(
            crate::projection::CameraPose::observer(
                Vec3::new(0.35, 1.75, 2.),
                Vec3::new(0.35, 1.75, 0.),
            ),
            extent,
        )
        .unwrap();
        let gear = &mut self.outfit.as_mut().unwrap().gear;
        assert_eq!(gear.has_particles(), in_hand);
        let before = gear.particle_clocks();
        if let Some(clocks) = before {
            assert_ne!(clocks[0].0, clocks[1].0);
            assert_ne!(clocks[1].0, clocks[2].0);
            for (_, t, live) in clocks {
                assert!((t - tick as f64 / 60.).abs() < 1e-8, "{tick}: {t}");
                if tick >= 90 {
                    assert!(live > 0);
                }
            }
        }
        let counts = [(true, first), (false, third)].map(|(hands, m)| {
            let quads = gear
                .prepare_particles(hands, m, extent, None)
                .unwrap()
                .to_vec();
            assert_eq!(
                quads,
                gear.prepare_particles(hands, m, extent, None).unwrap()
            );
            assert!(
                quads
                    .iter()
                    .flatten()
                    .all(|v| v.clip.iter().all(|p| p.is_finite()))
            );
            if !in_hand || tick == 0 {
                assert!(quads.is_empty());
            }
            quads.len()
        });
        let held = gear.particle_quads().to_vec();
        let camera =
            crate::inspect_projection::Camera::new([20., 140., 410., 450.], 0., 0.95, true)
                .unwrap();
        let cam = crate::item_billboards::Camera::new(
            camera.wgsl_matrix(),
            crate::item_billboards::Projection::Perspective,
            [450.; 2],
        )
        .unwrap();
        let source = gear.inspect_source();
        assert_eq!(source.is_some(), in_hand);
        let pass = source.map(|s| (s, &cam));
        gear.prepare_portrait(pass).unwrap();
        let portrait = gear.portrait_quads().to_vec();
        assert_eq!(gear.particle_quads(), held);
        assert!(
            portrait
                .iter()
                .flatten()
                .all(|v| v.clip.iter().all(|p| p.is_finite()))
        );
        if !in_hand || tick == 0 {
            assert!(portrait.is_empty());
        } else if tick >= 90 {
            assert!(!portrait.is_empty());
        }
        gear.prepare_portrait(None).unwrap();
        assert!(gear.portrait_quads().is_empty());
        gear.prepare_portrait(pass).unwrap();
        assert_eq!(gear.portrait_quads(), portrait);
        assert_eq!(gear.particle_clocks(), before);
        counts
    }
    pub(crate) fn check_new_steam_instances(&mut self, mut tick: u64) {
        use crate::character_capture::equipment::Loadout;
        let mut last_key = 0;
        for (uid, id) in [
            (12, 1931),
            (13, 1931),
            (14, 1938),
            (15, 1978),
            (16, 1129),
            (17, 14),
        ] {
            let loadout = Loadout {
                held: Some((uid, id)),
                ..Default::default()
            };
            assert!(self.set_loadout(loadout, tick, false).unwrap());
            self.wait_for_held_probe();
            self.sample_pose(tick, 1.).unwrap();
            let active = matches!(id, 1931 | 1938 | 1978);
            self.check_steam_pose(0, active);
            tick += 120;
            self.sample_pose(tick, 1.).unwrap();
            if let Some(clocks) = self.outfit.as_ref().unwrap().gear.particle_clocks() {
                assert!(clocks[0].0 > last_key);
                last_key = clocks[2].0;
            }
            self.check_steam_pose(120, active);
        }
    }
}

// The same pose is submitted bare, with the live stream, then bare again.
// This exercises both camera slots without a second clock or a world save.
impl Preview {
    pub(crate) fn draw_craft_probe(
        &mut self,
        r: &mut Renderer,
        geometry: &crate::scene::SceneGeometry,
        scene: &native_assets::cache::SceneCache,
        path: &std::path::Path,
    ) {
        let vm = self.viewmodel.as_ref().unwrap();
        let projection = vm.projection(&self.mesh, r.dimensions()).unwrap();
        let outfit = self.outfit.as_mut().unwrap();
        outfit.sample_pose(&self.mesh, true).unwrap();
        let positions = [outfit.positions()];
        let mut frame = self
            .handle
            .as_ref()
            .unwrap()
            .frame(
                self.mesh.revision().unwrap(),
                &positions,
                &[Affine::IDENTITY],
            )
            .unwrap()
            .with_held(outfit.gear.draw_slot())
            .unwrap()
            .with_outfit_page(0, outfit.face_origin, 0)
            .unwrap()
            .with_viewmodel(projection, vm.indices)
            .unwrap();
        if self.light.is_some() {
            frame = frame
                .with_surface_light([0., 0., 1., 1.])
                .unwrap()
                .with_normals(self.mesh.normals())
                .unwrap();
        }
        let eye = Vec3::from(scene.spawn) + Vec3::Y * 1.65;
        let yaw = scene.yaw_degrees.to_radians();
        let result = r
            .draw_player_view(
                geometry,
                crate::projection::CameraPose {
                    eye,
                    forward: Vec3::new(yaw.sin(), -0.1, -yaw.cos()),
                    up: Vec3::Y,
                },
                Some(path),
                Some(&frame),
            )
            .unwrap();
        assert!(result.presented && !result.needs_recreate);
        r.finish_character().unwrap();
    }
    pub(crate) fn draw_steam_probe(
        &mut self,
        r: &mut Renderer,
        scene: Option<&crate::scene::SceneGeometry>,
        first: bool,
        enabled: bool,
        path: &std::path::Path,
    ) -> usize {
        let extent = r.dimensions();
        let eye = Vec3::new(1.55, 1.65, -0.5);
        let target = Vec3::new(0., 1.45, -0.3);
        let vm = self.viewmodel.as_ref().unwrap();
        let projection = if first {
            vm.projection(&self.mesh, extent).unwrap()
        } else {
            // The unlit test scene uses draw_with_character's observer.
            glam::Mat4::perspective_rh(
                65_f32.to_radians(),
                extent[0] as f32 / extent[1] as f32,
                0.05,
                300.,
            ) * glam::Mat4::look_at_rh(eye, target, Vec3::Y)
        };
        let outfit = self.outfit.as_mut().unwrap();
        outfit.sample_pose(&self.mesh, first).unwrap();
        let slot = outfit.gear.draw_slot();
        let origin = outfit.face_origin;
        let quads = outfit
            .gear
            .prepare_particles(first, projection, extent, None)
            .unwrap();
        assert!(!quads.is_empty());
        outfit.gear.prepare_portrait(r.portrait_camera()).unwrap();
        let positions = [outfit.positions()];
        let visible = if enabled {
            outfit.gear.particle_quads()
        } else {
            &[]
        };
        let mut frame = self
            .handle
            .as_ref()
            .unwrap()
            .frame(
                self.mesh.revision().unwrap(),
                &positions,
                &[Affine::IDENTITY],
            )
            .unwrap()
            .with_held(slot)
            .unwrap()
            .with_outfit_page(0, origin, 0)
            .unwrap()
            .with_particles(
                visible,
                outfit.gear.particle_depth(),
                outfit.gear.portrait_quads(),
            );
        if first {
            frame = frame.with_viewmodel(projection, vm.indices).unwrap();
        }
        if self.light.is_some() {
            frame = frame
                .with_surface_light([0., 0., 1., 1.])
                .unwrap()
                .with_normals(self.mesh.normals())
                .unwrap();
        }
        let result = r
            .draw_with_character(scene, eye, target, Some(path), &frame)
            .unwrap();
        assert!(result.presented && !result.needs_recreate);
        r.finish_character().unwrap();
        visible.len()
    }
    pub(crate) fn select_stew_for_probe(&mut self) {
        use crate::character_capture::equipment::Loadout;
        let loadout = Loadout {
            held: Some((9, 1931)),
            ..Default::default()
        };
        assert!(self.set_loadout(loadout, 0, false).unwrap());
        self.wait_for_held_probe();
        for tick in 0..=180 {
            self.sample_pose(tick, 1.).unwrap();
        }
    }
}
