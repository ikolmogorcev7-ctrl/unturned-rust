use super::visibility::{Frame, MAX_VISIBLE, Range};
use super::{DefinitionId, SIDE, Vec3};
use crate::renderer::{Attachment, GroundItem, GroundModels, GroundShape};
use glam::Mat4;
use native_engine::inventory::MAX_LOCAL_ITEMS;

fn shape(kind: DefinitionId, size: [f32; 3]) -> GroundShape {
    let [x, y, z] = size;
    GroundShape {
        kind,
        shape: Attachment {
            vertices: vec![[0.; 3], [x, 0., z], [0., y, 0.]],
            colors: vec![[0, 128, 255, 255]; 3],
            uv: vec![],
            indices: vec![0, 1, 2],
        },
    }
}

#[test]
fn mesh_keeps_source_basis_even_for_tall_or_narrow_objects() {
    for size in [[1., 1., 1.], [0.1, 2., 0.5], [2., 0.1, 0.5]] {
        let mut models = GroundModels::default();
        let data = [shape(40001, size)];
        models.extend(&data, &[]).unwrap();
        let (rotation, offset) = models.local_pose(40001).unwrap();
        assert!((rotation * Vec3::Z).abs_diff_eq(-Vec3::Y, 1e-6));
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        let half = Vec3::from_array(models.half_extents(40001).unwrap());
        for (src, vertex) in data[0]
            .shape
            .vertices
            .iter()
            .zip(&models.meshes[&40001].vertices)
        {
            let p = rotation * Vec3::from_array(*src) + Vec3::from_array(offset);
            assert!(p.abs_diff_eq(Vec3::from_slice(vertex), 0.00001));
            assert_eq!(vertex[8], -1.);
            assert_eq!(vertex[5], 1.);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        assert!(lo.abs_diff_eq(Vec3::new(-half.x, 0., -half.z), 0.00001));
        assert!(hi.abs_diff_eq(Vec3::new(half.x, 2. * half.y, half.z), 0.00001));
        assert!(models.half_extents(1000).is_none());
    }
}

#[test]
fn world_override_and_bad_input_are_separate_from_equipment() {
    let mut models = GroundModels::default();
    let mut entry = shape(50001, [1.; 3]);
    entry.shape.uv = vec![[256., 128.]; 3];
    entry.shape.colors.clear();
    assert!(models.extend(std::slice::from_ref(&entry), &[]).is_err());
    let sheet = vec![255; SIDE * SIDE * 4];
    models.extend(&[entry], &sheet).unwrap();
    assert_eq!(&models.meshes[&50001].vertices[0][6..], &[0.5, 0.25, 0.]);
    let mut invalid = shape(18, [1.; 3]);
    invalid.shape.indices[0] = 4;
    assert!(
        models
            .extend(&[shape(50001, [2.; 3]), invalid], &[])
            .is_err()
    );
    assert_eq!(models.half_extents(50001), Some([0.5; 3]));
    models.extend(&[shape(50001, [2.; 3])], &[]).unwrap();
    assert_eq!(models.half_extents(50001), Some([1.; 3]));
    assert_eq!(models.meshes[&50001].vertices[0][8], -1.);
    assert!(models.extend(&[shape(19, [f32::NAN; 3])], &[]).is_err());
    assert!(
        models
            .extend(&[shape(20, [1.; 3]), shape(20, [1.; 3])], &[])
            .is_err()
    );
}

#[test]
fn world_overrides_mix_shared_uv_and_untextured_materials() {
    fn textured(kind: u16) -> GroundShape {
        let mut m = shape(kind, [1.; 3]);
        m.shape.colors.clear();
        m.shape.uv = vec![[128., 64.]; 3];
        m
    }
    let sheet = vec![255; SIDE * SIDE * 4];
    let base = textured(1);
    let mut models = GroundModels::new(std::iter::once((base.kind, &base.shape)), &sheet).unwrap();
    let incoming = sheet.as_ptr();
    models.extend(&[textured(2)], sheet).unwrap();
    let copied = if models.sheets[1].as_ptr() == incoming {
        0
    } else {
        models.sheets[1].len()
    };
    eprintln!("page copied bytes={copied}");
    assert_eq!(copied, 0);
    assert_eq!(models.sheets[0], models.sheets[1]);
    models
        .extend(&[textured(1), shape(3, [1.; 3])], &[])
        .unwrap();
    assert_eq!(models.sheets.len(), 2);
    assert_eq!(&models.meshes[&1].vertices[0][6..], &[0.25, 0.125, 0.]);
    assert_eq!(models.meshes[&2].vertices[0][8], 1.);
    assert_eq!(models.meshes[&3].vertices[0][8], -1.);
}

fn example() -> Frame {
    let mut frame = Frame::default();
    for (kind, first) in [(7, 0), (12, 3)] {
        frame.ranges.insert(
            kind,
            Range {
                first,
                count: 3,
                half: Vec3::splat(0.1),
            },
        );
    }
    frame
}

fn item(id: u32, kind: u16, x: f32) -> GroundItem {
    GroundItem {
        id,
        kind,
        rotation: glam::Quat::IDENTITY,
        position: [x, 0., 0.5],
    }
}

#[test]
fn visible_instances_share_batches_and_only_the_target_gets_a_mask() {
    let mut frame = example();
    let drops = [
        item(10, 12, 0.),
        item(11, 7, 0.5),
        item(12, 12, 0.5),
        item(13, 12, -5.),
        item(14, 99, 0.),
    ];
    let color = [0.35, 0., 0.8];
    frame.set(&drops, [0.; 3], Some((12, color)));
    frame.prepare(Mat4::IDENTITY);
    assert_eq!(frame.instances.len(), 3);
    assert_eq!(frame.batches.len(), 2);
    assert_eq!(frame.batches[1].count, 2);
    let (selected, ink) = frame.mask.unwrap();
    assert_eq!(selected.range.first, 3);
    assert_eq!(selected.count, 1);
    assert_eq!(frame.instances[selected.start as usize][0], 0.5);
    assert_eq!(ink, color);
    frame.set(&drops, [75., 0., 0.], Some((12, color)));
    frame.prepare(Mat4::IDENTITY);
    assert!(frame.instances.is_empty());
    assert!(frame.mask.is_none());
    frame.set(&drops[..2], [0.; 3], Some((12, color)));
    frame.prepare(Mat4::IDENTITY);
    assert!(frame.mask.is_none());
    assert_eq!(frame.instances.len(), 2);
}

#[test]
fn stacked_session_reserves_space_for_a_late_focus() {
    let mut frame = example();
    let mut drops = (0..MAX_LOCAL_ITEMS)
        .map(|id| item(id as u32, 7, 0.))
        .collect::<Vec<_>>();
    let last = drops.last_mut().unwrap();
    last.kind = 12;
    let selected = Some((last.id, [1.; 3]));
    frame.set(&drops, [0.; 3], selected);
    frame.prepare(Mat4::IDENTITY);
    assert_eq!(frame.instances.len(), 4);
    assert_eq!(frame.mask.unwrap().0.range.first, 3);
    assert_eq!(drops.len(), MAX_LOCAL_ITEMS);
    frame.set(&drops, [0.; 3], None);
    frame.prepare(Mat4::IDENTITY);
    assert_eq!(frame.batches.len(), 1);
    assert!(frame.mask.is_none());
}

#[test]
fn distributed_drops_keep_target_under_instance_and_geometry_budgets() {
    let mut frame = example();
    let mut drops = (0..=MAX_VISIBLE)
        .map(|i| {
            let mut drop = item(i as u32, 7, (i % 32) as f32 * 0.25);
            drop.position[2] += (i / 32) as f32 * 0.25;
            drop
        })
        .collect::<Vec<_>>();
    let last = drops.last_mut().unwrap();
    last.kind = 12;
    last.position[0] = 10.;
    let selected = Some((last.id, [1.; 3]));
    let vp = Mat4::from_scale(Vec3::splat(0.05));
    frame.set(&drops, [0.; 3], selected);
    frame.prepare(vp);
    assert_eq!(frame.instances.len(), MAX_VISIBLE);
    assert_eq!(frame.mask.unwrap().0.range.first, 3);
    let mut dense = example();
    dense.ranges.get_mut(&7).unwrap().count = 65535;
    dense.set(&drops, [0.; 3], selected);
    dense.prepare(vp);
    assert_eq!(dense.mask.unwrap().0.range.first, 3);
    assert!(dense.instances.len() <= 33);
}

#[test]
fn bucketed_ground_keeps_exact_distance_boundaries_and_negative_cells() {
    let mut frame = example();
    let drops: Vec<_> = (0..4000)
        .map(|id| item(id + 1, 7, id as f32 - 2000.))
        .collect();
    for x in [-1056.01, -32., -0.01, 0., 32., 1980.] {
        frame.set(&drops, [x, 0., 0.5], None);
        frame.prepare(Mat4::ZERO);
        let reference: Vec<_> = drops
            .iter()
            .filter(|d| (d.position[0] - x).abs() <= 64.)
            .map(|d| d.id)
            .collect();
        assert_eq!(frame.drawn().map(|d| d.id).collect::<Vec<_>>(), reference);
    }
}
