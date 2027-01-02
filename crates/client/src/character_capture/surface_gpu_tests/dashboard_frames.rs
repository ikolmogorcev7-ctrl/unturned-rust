//! Off-screen scene and real presentation used by both dashboard sweeps.
use super::*;

type Output<'a> = dyn FnMut(&mut Renderer, Option<&str>) + 'a;

pub(super) fn capture(
    dir: &Path,
    backend: &str,
    size: [u32; 2],
    count: u64,
    sweep: impl FnOnce(&mut Renderer, &mut Output<'_>),
) {
    let (mut events, mut window, mut renderer) = renderer_at(backend, size);
    assert_eq!(renderer.dimensions(), size);
    let plan = CharacterPlan::new(
        GENERATION,
        &[CharacterMeshInput {
            vertex_count: QUAD.len(),
            indices: &INDICES,
            tint: TINT,
        }],
    )
    .unwrap();
    let handle = renderer.install_character(Arc::new(plan)).unwrap();
    // Move the scene quad out of view. These translucent controls need
    // the same clear colour behind the full rectangle and its visible rows.
    let offscreen = QUAD.map(|[x, y, z]| [x - 6., y, z]);
    let positions = [offscreen.as_slice()];
    let mut n = 0;
    sweep(&mut renderer, &mut |r, tag| {
        events.pump_app_events(Some(Duration::ZERO), &mut window);
        let Some(tag) = tag else {
            let builds = r.swapchain_builds();
            r.recreate(window.0.as_ref().unwrap()).unwrap();
            assert_eq!(r.swapchain_builds(), builds + 1);
            assert_eq!(r.dimensions(), size);
            return;
        };
        n += 1;
        let frame = handle.frame(n, &positions, &[Affine::IDENTITY]).unwrap();
        let path = dir.join(format!("{tag}.png"));
        let outcome = r
            .draw_with_character(None, EYE, Vec3::ZERO, Some(&path), &frame)
            .unwrap();
        assert!(outcome.presented && !outcome.needs_recreate);
        r.finish_character().unwrap();
    });
    assert_eq!(n, count);
    renderer.remove_character().unwrap();
    drop(renderer);
    drop(window);
    drop(events);
    assert_eq!(validation(), [0; 3]);
}

pub(super) fn pixels(dir: &Path, tag: &str, size: [u32; 2]) -> Vec<u8> {
    let file = File::open(dir.join(format!("{tag}.png"))).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; size[0] as usize * size[1] as usize * 4];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!([frame.width, frame.height], size);
    assert_eq!(frame.buffer_size(), pixels.len());
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    reader.finish().unwrap();
    pixels
}
