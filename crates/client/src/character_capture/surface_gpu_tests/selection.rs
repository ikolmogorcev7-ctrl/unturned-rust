//! The same position tail is alternately invisible, a triangle and a quad.
//! The diagnostic colors make stale UV bindings and incorrect prefix draws observable.
use super::*;

const FRAMES: [(bool, Option<usize>); 8] = [
    (false, None),
    (false, Some(0)),
    (false, Some(1)),
    (false, Some(0)),
    (true, Some(0)),
    (true, Some(1)),
    (true, None),
    (false, None),
];

fn exercise(dir: &Path, backend: &str) {
    let (mut events, mut window, mut r) = validated_renderer(backend);
    let indices: [u32; 15] = [0, 2, 3, 0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 2, 3];
    let mut plan = CharacterPlan::new(
        GENERATION,
        &[CharacterMeshInput {
            vertex_count: 8,
            indices: &indices,
            tint: TINT,
        }],
    )
    .unwrap();
    plan.set_held_ranges(&[[3, 3], [4, 6]]).unwrap();
    let plan = Arc::new(plan);
    let surface = first();
    let uv: Vec<u8> = [(4, 1. / 6.), (3, 0.5), (4, 5. / 6.)]
        .into_iter()
        .flat_map(|(n, u)| std::iter::repeat_n([u, 0.25], n))
        .flatten()
        .flat_map(f32::to_ne_bytes)
        .collect();
    assert!(r.install_character(plan.clone()).is_err());
    let mut input = surface.input();
    input.uv0_native_bytes = &uv[..8 * 8];
    assert!(r.install_textured_character(plan.clone(), input).is_err());
    let mut input = surface.input();
    input.uv0_native_bytes = &uv;
    let handle = r.install_textured_character(plan, input).unwrap();
    let mut positions = [[0.; 3]; 8];
    positions[..4].copy_from_slice(&QUAD);
    let mut held = 0;
    for (i, (hands, slot)) in FRAMES.into_iter().enumerate() {
        events.pump_app_events(Some(Duration::ZERO), &mut window);
        let count = match slot {
            None => 0,
            Some(0) => 3,
            _ => 4,
        };
        positions[4..].fill([0.; 3]);
        for (dst, [x, y, _]) in positions[4..].iter_mut().zip(&QUAD[..count]) {
            *dst = [*x, *y, 0.2];
        }
        let streams = [positions.as_slice()];
        let number = i as u64 + 1;
        let mut frame = handle
            .frame(number, &streams, &[Affine::IDENTITY])
            .unwrap()
            .with_held(slot)
            .unwrap();
        if hands {
            let vp = glam::Mat4::from_translation(Vec3::new(0., 0., 0.5))
                * glam::Mat4::from_scale(Vec3::new(1. / 3., -0.5, -1.));
            frame = frame.with_viewmodel(vp, 3).unwrap();
        }
        let path = dir.join(format!("selection-{i}.png"));
        let outcome = r
            .draw_with_character(None, EYE, Vec3::ZERO, Some(&path), &frame)
            .unwrap();
        assert!(outcome.presented && !outcome.needs_recreate);
        r.finish_character().unwrap();
        held += u64::from(slot.is_some());
        let snap = r.character_snapshot_for_test().unwrap();
        let stats = snap.stats;
        assert_eq!(r.character_installations(), 1);
        assert_eq!(stats.completed_frames, number);
        assert_eq!(stats.held_draws, held);
        assert_eq!(stats.submitted_draws, number + held);
        assert_eq!(stats.completed_draws, stats.submitted_draws);
        assert_eq!(stats.uv_uploads, 1);
        assert_eq!(stats.index_uploads, 1);
        assert_eq!(stats.texture_uploads, 1);
        assert_eq!(stats.position_upload_bytes, number * 96);
        assert_eq!(stats.uv_upload_bytes, 88);
        assert_eq!(stats.index_upload_bytes, 60);
        verify_guarded(&snap.uv0.unwrap().guarded_bytes, &uv);
        let mesh = &snap.meshes[0];
        verify_guarded(
            &mesh.index.guarded_bytes,
            indices.map(u32::to_ne_bytes).as_flattened(),
        );
        verify_guarded(
            &mesh.position.guarded_bytes,
            positions
                .map(|p| p.map(f32::to_ne_bytes))
                .as_flattened()
                .as_flattened(),
        );
    }
    r.remove_character().unwrap();
    assert_eq!(
        r.character_live_allocation_counts_for_test().unwrap()["character"],
        0
    );
    drop(r);
    drop(window);
    drop(events);
    assert_eq!(validation(), [0; 3]);
}

fn verify(dir: &Path, _: &str) {
    let mut first = None;
    for (i, (hands, slot)) in FRAMES.into_iter().enumerate() {
        let (_, rgba) = read_capture(&dir.join(format!("selection-{i}.png")));
        // The abbreviated first-person prefix covers only the lower left.
        let upper = slot.map_or(if hands { 6 } else { 0 }, |n| n + 1);
        let lower = if slot == Some(1) { 2 } else { 0 };
        for (center, color) in [(2, upper), (3, lower), (6, 6)] {
            let [cx, cy] = reference::CENTERS[center];
            let expected = Appearance::First.rgb(color);
            for y in cy - 1..=cy + 1 {
                for x in cx - 1..=cx + 1 {
                    let p = (y * EXTENT[0] as usize + x) * 4;
                    assert_eq!(rgba[p + 3], 255);
                    assert!(
                        rgba[p..p + 3]
                            .iter()
                            .zip(expected)
                            .all(|(&v, c)| v.abs_diff(c) <= reference::TOLERANCE),
                        "frame {i} at {x},{y}: {:?} vs {expected:?}",
                        &rgba[p..p + 3]
                    );
                }
            }
        }
        if i == 0 {
            first = Some(sha256(&rgba));
        }
        if i == FRAMES.len() - 1 {
            assert_eq!(Some(sha256(&rgba)), first);
        }
    }
}

#[test]
#[ignore = "HELD_RANGE_BACKEND=rtx or swiftshader, sync validation, tools/dev.ps1 -Gpu"]
fn selects_one_held_range_without_reinstall() {
    let test = format!(
        "{}::selects_one_held_range_without_reinstall",
        module_path!().split_once("::").unwrap().1
    );
    supervise("HELD_RANGE", &test, exercise, verify);
}
