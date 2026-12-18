//! Compare the actual posed buffers against a separate, offline hierarchy walk.
use super::*;

impl Preview {
    pub(crate) fn check_can_pose(&self, reference: &[u8], frame: usize, time: f32) -> f32 {
        assert_eq!(self.mesh.overlay_phase().unwrap().1, time);
        let gear = &self.outfit.as_ref().unwrap().gear;
        let offset: usize = gear
            .models
            .iter()
            .take_while(|m| m.kind != 13)
            .map(|m| m.shape.vertices.len())
            .sum();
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
}
