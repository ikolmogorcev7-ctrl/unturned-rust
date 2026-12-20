use super::{DrawStats, Frustum, Visibility, for_each_object_draw, levels::*};
use crate::scene::{SceneGeometry, StaticObject};
use glam::{Mat4, Vec3};
use native_assets::cache::{Instance, RenderVertex, SCHEMA, SceneCache, Terrain};
use native_engine::Simulator;
use std::ops::Range;

pub(super) fn objects(count: usize, profile: &str) -> Vec<StaticObject> {
    let mut seed = 0x7d57_1f1du32;
    let mut first_vertex = 6;
    (0..count)
        .map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let x = match profile {
                "inside" => 0.,
                "reject" => -4.,
                "alternating" => {
                    if i & 1 == 0 {
                        0.
                    } else {
                        -4.
                    }
                }
                "mixed" => match seed >> 28 {
                    0 => 1. + f32::EPSILON,
                    1 => -1.125,
                    _ => (seed >> 8) as f32 * (4. / 16777216.) - 2.,
                },
                _ => panic!("Unknown test profile"),
            };
            let vertex_count = if i % 5 == 0 { 6 } else { 3 };
            let item = StaticObject {
                first_vertex,
                vertex_count,
                bounds: [[x, -0.5, 0.25], [x + 0.125, 0.5, 0.75]],
            };
            first_vertex += vertex_count;
            item
        })
        .collect()
}

pub(super) fn cache(items: &[StaticObject]) -> SceneCache {
    fn vertex(position: [f32; 3]) -> RenderVertex {
        RenderVertex {
            position,
            color: [1.; 3],
            uv: [0.; 2],
            texture: -1,
        }
    }
    let mut vertices: Vec<_> = [
        [0., 0., 0.],
        [0., 0., 1.],
        [1., 0., 1.],
        [0., 0., 0.],
        [1., 0., 1.],
        [1., 0., 0.],
    ]
    .map(vertex)
    .into();
    let mut instances = Vec::new();
    for (i, object) in items.iter().enumerate() {
        let start = vertices.len();
        assert_eq!(start, object.first_vertex as usize);
        let [lo, hi] = object.bounds;
        for _ in 0..object.vertex_count / 3 {
            vertices.extend([lo, hi, [hi[0], lo[1], lo[2]]].map(vertex));
        }
        instances.push(Instance {
            id: format!("test/{i}"),
            asset_guid: "1".repeat(32),
            asset_name: "test".into(),
            vertices: [start, vertices.len()],
        });
    }
    SceneCache {
        schema: SCHEMA,
        map: "test".into(),
        sdk_revision: "test".into(),
        source_version: "test".into(),
        rights_status: "test".into(),
        sources: vec![],
        terrain: Terrain {
            origin: [0.; 2],
            spacing: 1.,
            dimensions: [2; 2],
            heights: vec![0.; 4],
        },
        spawn: [0.; 3],
        yaw_degrees: 0.,
        vertices,
        terrain_vertices: 6,
        texture_side: 1,
        textures: vec![],
        instances,
        box_colliders: vec![],
        triangle_colliders: vec![],
        ladders: vec![],
        diagnostics: vec![],
    }
}

/// Test-only reference for out-of-schema sizes or invalid bounds. End a run
/// on the first hidden object. Cross-check this scan with the real serial
/// renderer for every representable probe before using it for larger inputs.
pub(super) fn scan(
    items: &[StaticObject],
    matrix: Mat4,
    mut emit: impl FnMut(Range<u32>),
) -> DrawStats {
    let f = Frustum::new(matrix).unwrap();
    let mut stats = DrawStats {
        submitted_vertices: 6,
        draw_calls: 1,
        ..DrawStats::default()
    };
    let mut start = None;
    for item in items {
        if f.visible(item.bounds) {
            start.get_or_insert(item.first_vertex);
            stats.submitted_objects += 1;
            stats.submitted_vertices += item.vertex_count as usize;
        } else {
            if let Some(first) = start.take() {
                emit(first..item.first_vertex);
                stats.draw_calls += 1;
            }
            stats.culled_objects += 1;
            stats.culled_vertices += item.vertex_count as usize;
        }
    }
    if let Some(first) = start {
        let last = items.last().unwrap();
        emit(first..last.first_vertex + last.vertex_count);
        stats.draw_calls += 1;
    }
    stats
}

fn verify(visibility: &mut Visibility, geometry: &SceneGeometry, matrix: Mat4, enabled: bool) {
    let mut expected = Vec::new();
    let stats = for_each_object_draw(geometry, matrix, enabled, |r| expected.push(r));
    let caller = std::thread::current().id();
    let mut actual = Vec::new();
    let result = visibility.for_each_object_draw(geometry, matrix, enabled, |r| {
        assert_eq!(std::thread::current().id(), caller);
        actual.push(r);
    });
    assert_eq!(stats, result);
    assert_eq!(expected, actual);
    if enabled
        && let Some(items) = geometry.static_objects()
        && let Some(f) = Frustum::new(matrix)
    {
        actual.clear();
        let forced = visibility.draw_partition(items, geometry.floor_vertices(), &f, |r| {
            assert_eq!(std::thread::current().id(), caller);
            actual.push(r);
        });
        assert_eq!(stats, forced);
        assert_eq!(expected, actual);
    }
}

#[test]
fn shared_executor_matches_serial_across_words_scenes_and_cameras() {
    for threads in [1, 2, 4, 8] {
        let sim = Simulator::new(threads).unwrap();
        let mut frame = Visibility::new(sim.executor().clone()).unwrap();
        assert!(frame.scratch_bytes() > 0);
        assert!(!frame.admits(8191));
        assert_eq!(frame.admits(8192), threads == 4);
        frame.prepare_probe();
        let scratch = frame.scratch_bytes();
        for n in [
            0, 1, 32, 63, 64, 65, 127, 128, 129, 511, 512, 513, 8193, 10000, 64, 7,
        ] {
            let g = SceneGeometry::from_cache(&cache(&objects(n, "mixed"))).unwrap();
            assert_eq!(g.object_tree.is_some(), n >= 512);
            let revision = g.static_revision();
            let ptr = g.static_vertices().as_ptr();
            for matrix in [
                Mat4::IDENTITY,
                Mat4::from_scale(Vec3::splat(0.1)),
                Mat4::from_translation(Vec3::X * 10.),
                Mat4::perspective_rh(1.1, 2.4, 0.1, 30.)
                    * Mat4::look_at_rh(Vec3::new(2., 0., 1.), Vec3::ZERO, Vec3::Y),
                Mat4::ZERO,
                Mat4::from_cols_array(&[f32::NAN; 16]),
                Mat4::IDENTITY,
            ] {
                verify(&mut frame, &g, matrix, true);
            }
            verify(&mut frame, &g, Mat4::IDENTITY, false);
            assert_eq!(frame.scratch_bytes(), scratch);
            assert_eq!(g.static_vertices().as_ptr(), ptr);
            assert_eq!(g.static_revision(), revision);
        }
        assert!(!frame.admits(32));
        assert!(!frame.admits(usize::MAX));
    }
}

#[test]
fn gaps_empty_instances_and_invalid_bounds_remain_conservative() {
    let sim = Simulator::new(4).unwrap();
    let mut frame = Visibility::new(sim.executor().clone()).unwrap();
    let mut input = cache(&objects(10000, "mixed"));
    input.instances[0].vertices = [6, 6];
    let g = SceneGeometry::from_cache(&input).unwrap();
    assert!(g.static_objects().is_none());
    verify(&mut frame, &g, Mat4::IDENTITY, true);
    input.instances[1].vertices[0] = 6;
    let g = SceneGeometry::from_cache(&input).unwrap();
    assert_eq!(g.static_objects().unwrap().len(), 9999);
    verify(&mut frame, &g, Mat4::IDENTITY, true);

    // Nonfinite geometry is rejected at import. Exercise the immutable
    // partition directly to ensure that unknown bounds do not cause holes.
    let mut items = objects(32771, "reject");
    for i in [0, 62, 63, 64, 65, 255, 256, 511, 512, 32770] {
        items[i].bounds = match i % 5 {
            0 => [[f32::NAN; 3]; 2],
            1 => [[1.; 3], [0.; 3]],
            2 => [[f32::INFINITY; 3]; 2],
            3 => [[1. + f32::EPSILON, 0., 0.5]; 2],
            _ => [[-1., 0., 1.]; 2],
        };
    }
    let mut expected = Vec::new();
    let stats = scan(&items, Mat4::IDENTITY, |r| expected.push(r));
    assert_eq!((stats.submitted_objects, expected.len()), (10, 5));
    let mut got = Vec::new();
    let f = Frustum::new(Mat4::IDENTITY).unwrap();
    assert_eq!(frame.draw_partition(&items, 6, &f, |r| got.push(r)), stats);
    assert_eq!(got, expected);
}

#[test]
fn projection_height_and_lod_keep_fine_geometry_on_uncertainty() {
    let bounds = [[-1., -1., -5.], [1., 1., -4.]];
    for aspect in [1., 16. / 9., 43. / 18.] {
        let projection = Mat4::perspective_rh(std::f32::consts::FRAC_PI_2, aspect, 1., 100.);
        // At z = -4 the full frustum height is eight. The box spans two.
        let h = projected_height(projection, bounds).unwrap();
        assert!((h - 0.25).abs() < 1e-6);
        for b in [
            [[-1., -1., -5.], [1., 1., -0.5]],
            [[-1., -1., -5.], [1., 1., 1.]],
            [[0.; 3]; 2],
            [[f32::NAN; 3]; 2],
            [[0.; 3], [-1.; 3]],
        ] {
            assert_eq!(projected_height(projection, b), None);
        }
    }
    assert_eq!(projected_height(Mat4::ZERO, bounds), None);
    assert_eq!(
        projected_height(Mat4::IDENTITY, [[-1., -2., 0.5], [1., 2., 0.5]]),
        Some(2.)
    );
    // Illustrative thresholds supplied only by the test.
    let t = [0.5, 0.25];
    for (height, expected) in [(1., 0), (0.5, 0), (0.49, 1), (0.25, 1), (0.24, 2)] {
        assert_eq!(select_lod(Some(height), 3, &t), expected);
    }
    for h in [
        None,
        Some(0.),
        Some(-1.),
        Some(f64::NAN),
        Some(f64::INFINITY),
    ] {
        assert_eq!(select_lod(h, 3, &t), 0);
    }
    for levels in [0, 1, 2, 4] {
        assert_eq!(select_lod(Some(0.1), levels, &t), 0);
    }
    for bad in [
        [0.5, 0.5],
        [0.2, 0.5],
        [0.5, 0.],
        [0.5, f64::NAN],
        [f64::INFINITY, 0.2],
    ] {
        assert_eq!(select_lod(Some(0.1), 3, &bad), 0);
    }
}

/// Switching cameras, changing the immutable scene or changing even one f32
/// bit must invalidate a previous result. Disabled culling never consumes it.
#[test]
fn same_view_reuses_only_exact_revision_and_camera() {
    let sim = Simulator::new(4).unwrap();
    let mut frame = Visibility::new(sim.executor().clone()).unwrap();
    let scene = SceneGeometry::from_cache(&cache(&objects(8192, "inside"))).unwrap();
    let other = SceneGeometry::from_cache(&cache(&objects(8192, "reject"))).unwrap();
    let scratch = frame.scratch_bytes();
    let m = Mat4::IDENTITY;
    let mut shifted = m;
    shifted.w_axis.x = f32::EPSILON;
    let moved = Mat4::from_translation(Vec3::X * 4.);
    let mut run = |g: &SceneGeometry, matrix, enabled, builds| {
        let mut old = None;
        let mut new = None;
        let stats = for_each_object_draw(g, matrix, enabled, |r| assert!(old.replace(r).is_none()));
        let actual =
            frame.for_each_object_draw(g, matrix, enabled, |r| assert!(new.replace(r).is_none()));
        assert_eq!((actual, new), (stats, old));
        assert_eq!(frame.builds(), builds);
        assert_eq!(frame.scratch_bytes(), scratch);
    };
    for _ in 0..96 {
        run(&scene, m, true, 1);
    }
    run(&scene, shifted, true, 2);
    run(&scene, moved, true, 3);
    run(&scene, moved, false, 3);
    run(&scene, Mat4::ZERO, true, 3);
    run(&scene, moved, true, 3);
    run(&other, moved, true, 4);
    run(&other, m, true, 5);
    run(&scene, m, true, 6);
}
