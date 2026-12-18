//! Compare the actual posed buffers against a separate, offline hierarchy walk.
use super::*;

impl Preview {
    pub(crate) fn check_can_pose(&self, reference: &[u8], frame: usize, time: f32) -> f32 {
        assert_eq!(self.mesh.overlay_phase().unwrap().1, time);
        let gear = &self.outfit.as_ref().unwrap().gear;
        let offset = gear.hand_offset();
        let mut hands = Vec::new();
        let mut body = Vec::new();
        let mut portrait = Vec::new();
        gear.sample(&self.mesh, true, &mut hands).unwrap();
        gear.sample(&self.mesh, false, &mut body).unwrap();
        gear.inspect(&self.mesh, &mut portrait).unwrap();
        let visible = &portrait.iter().find(|p| p.0 == 13).unwrap().1.vertices;
        assert_eq!(visible.len(), 234);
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
        let (plan, _) =
            build_outfitted_plan(&mut self.mesh, self.light.is_some(), self.outfit.as_mut())
                .unwrap();
        let handle = CharacterHandle::installed(plan.clone());
        let outfit = self.outfit.as_ref().unwrap();
        let gear = &outfit.gear;
        let all: usize = gear.models.iter().map(|m| m.shape.vertices.len()).sum();
        let max = gear
            .models
            .iter()
            .map(|m| m.shape.vertices.len())
            .max()
            .unwrap();
        let base =
            self.mesh.positions().unwrap().len() + outfit.parts.iter().map(Vec::len).sum::<usize>();
        let tail = base + gear.hand_offset();
        assert_eq!(gear.pose_vertices(), gear.hand_offset() + max);
        assert!(all > max);
        assert_eq!(outfit.upload.as_ref().unwrap().uv.len(), (tail + all) * 8);
        let mut allocation = None;
        let mut display = Vec::new();
        let mut tick = 0;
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
        ] {
            tick += 90;
            let loadout = Loadout {
                held,
                weapons: [Some((4, 97)), Some((5, 97))],
            };
            assert!(self.set_loadout(loadout, tick, false).unwrap());
            self.sample_pose(tick, 1.).unwrap();
            let outfit = self.outfit.as_mut().unwrap();
            let slot = outfit.gear.selected;
            assert_eq!(slot.map(|s| outfit.gear.models[s].kind), held.map(|p| p.1));
            outfit.gear.inspect(&self.mesh, &mut display).unwrap();
            let stowed = if matches!(held, Some((_, 97))) { 1 } else { 2 };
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
                    .with_held(slot)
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
