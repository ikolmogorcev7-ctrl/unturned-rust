use native_assets::cache::{Instance, RenderVertex, SCHEMA, SceneCache, Terrain, TextureLayer};
/// A synthetic import exercises both texture-array layers without distributing
/// original resources. White vertex colours ensure the observed red/yellow can
/// only come from the uploaded textures, rather than a CPU colour substitute.
pub fn imported_fixture() -> SceneCache {
    let vertex = |position, uv, texture| RenderVertex {
        position,
        color: [1.; 3],
        uv,
        texture,
    };
    let floor = [
        [-32., 5., -32.],
        [-32., 5., 32.],
        [32., 5., 32.],
        [-32., 5., -32.],
        [32., 5., 32.],
        [32., 5., -32.],
    ];
    let triangle = [[-4., 5., -12.], [4., 5., -12.], [0., 11., -12.]];
    let mut vertices: Vec<_> = floor
        .into_iter()
        .map(|p| vertex(p, [(p[0] + 32.) / 64., (p[2] + 32.) / 64.], 0))
        .collect();
    vertices.extend(
        triangle
            .into_iter()
            .zip([[0., 0.], [1., 0.], [0.5, 1.]])
            .map(|(p, uv)| vertex(p, uv, 1)),
    );
    SceneCache {
        schema: SCHEMA,
        map: "synthetic-import-regression".into(),
        sdk_revision: "synthetic".into(),
        source_version: "synthetic".into(),
        rights_status: "synthetic-test-data".into(),
        sources: vec![],
        terrain: Terrain {
            origin: [-32.; 2],
            spacing: 64.,
            dimensions: [2; 2],
            heights: vec![5.; 4],
        },
        spawn: [0., 5., 10.],
        yaw_degrees: 0.,
        vertices,
        terrain_vertices: 6,
        texture_side: 1,
        textures: vec![
            TextureLayer {
                id: "synthetic/solid-red-terrain".into(),
                rgba: vec![255, 0, 0, 255],
            },
            TextureLayer {
                id: "synthetic/solid-yellow-model".into(),
                rgba: vec![255, 255, 0, 255],
            },
        ],
        instances: vec![Instance {
            id: "synthetic/triangle/1".into(),
            asset_guid: "1".repeat(32),
            asset_name: "synthetic-yellow-triangle".into(),
            vertices: [6, 9],
        }],
        box_colliders: vec![],
        triangle_colliders: vec![triangle],
        ladders: vec![],
        diagnostics: vec![],
    }
}
