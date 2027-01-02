//! Optional source-height proof, independent of bundle decoding and rendering.
//! Only the four explicitly named Tutorial heightmaps are read from installation.
//! This proves source samples/native topology, not Unity TerrainCollider parity.

use native_assets::cache::{SceneCache, SourceFile};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::PathBuf};

const SIDE: usize = 257;
const TILE_BYTES: usize = SIDE * SIDE * 2;
const FILES: [([i32; 2], &str); 4] = [
    (
        [-1, -1],
        "Maps/Tutorial/Landscape/Heightmaps/Tile_-1_-1_Source.heightmap",
    ),
    (
        [-1, 0],
        "Maps/Tutorial/Landscape/Heightmaps/Tile_-1_0_Source.heightmap",
    ),
    (
        [0, -1],
        "Maps/Tutorial/Landscape/Heightmaps/Tile_0_-1_Source.heightmap",
    ),
    (
        [0, 0],
        "Maps/Tutorial/Landscape/Heightmaps/Tile_0_0_Source.heightmap",
    ),
];

struct Tile {
    coord: [i32; 2],
    bytes: Vec<u8>,
}
impl Tile {
    fn raw(&self, x: usize, z: usize) -> u16 {
        assert!(x < SIDE && z < SIDE);
        let index = (z * SIDE + x) * 2;
        u16::from_be_bytes([self.bytes[index], self.bytes[index + 1]])
    }
}

fn manifest<'a>(scene: &'a SceneCache, relative: &str) -> &'a SourceFile {
    let mut matching = scene
        .sources
        .iter()
        .filter(|source| source.path == relative);
    let source = matching
        .next()
        .expect("Heightmap is absent from scene manifest");
    assert!(matching.next().is_none(), "Duplicate heightmap provenance");
    assert_eq!(source.bytes, TILE_BYTES as u64);
    assert_eq!(source.sha256.len(), 64);
    source
}

fn read_tile(root: &std::path::Path, relative: &str, expected: &SourceFile) -> Vec<u8> {
    let mut file = File::open(root.join(relative)).expect("Open explicit heightmap read-only");
    let metadata = file.metadata().unwrap();
    assert!(metadata.is_file());
    assert_eq!(metadata.len(), TILE_BYTES as u64, "Heightmap byte budget");
    let mut bytes = vec![0; TILE_BYTES];
    file.read_exact(&mut bytes)
        .expect("Exact bounded heightmap read");
    assert_eq!(
        file.read(&mut [0_u8; 1]).unwrap(),
        0,
        "Heightmap grew during read"
    );
    assert_eq!(
        format!("{:x}", Sha256::digest(&bytes)),
        expected.sha256,
        "Heightmap source fingerprint"
    );
    bytes
}

fn sample_y(raw: u16) -> f32 {
    // SDK readHeightmap -> normalized float -> Landscape.getWorldHeight.
    // Preserve each f32 operation; an f64 division here would change samples.
    let normalized = f32::from(raw) / 65535.0_f32;
    normalized * 2048.0_f32 - 1024.0_f32
}

#[test]
#[ignore = "Requires explicit UNTURNED_ORIGINAL_ROOT and UNTURNED_SCENE_CACHE; read-only original proof"]
fn original_tutorial_height_samples_seams_and_render_prefix_are_exact() {
    let root = PathBuf::from(
        std::env::var_os("UNTURNED_ORIGINAL_ROOT")
            .expect("Explicit original installation required"),
    );
    let cache = PathBuf::from(
        std::env::var_os("UNTURNED_SCENE_CACHE").expect("Explicit native scene cache required"),
    );
    // load bounds the scene byte buffer and validates it; no whole bundle import.
    let scene = SceneCache::load(&cache).expect("Bounded, validated native scene");
    assert_eq!(scene.map, "Tutorial");
    assert_eq!(
        scene.sdk_revision,
        "c8f74c43e229e0510f246b17c0650c050ae0d203"
    );
    assert_eq!(scene.terrain.origin, [-96.0, -160.0]);
    assert_eq!(scene.terrain.spacing, 4.0);
    assert_eq!(scene.terrain.dimensions, [65, 65]);
    assert_eq!(scene.terrain.heights.len(), 4_225);
    assert_eq!(scene.terrain_vertices, 24_576);

    let tiles: Vec<Tile> = FILES
        .iter()
        .map(|&(coord, relative)| Tile {
            coord,
            bytes: read_tile(&root, relative, manifest(&scene, relative)),
        })
        .collect();
    let mut edge_pairs = 0;
    for (a, b, x_seam) in [(0, 2, true), (1, 3, true), (0, 1, false), (2, 3, false)] {
        for i in 0..SIDE {
            let (left, right) = if x_seam {
                (tiles[a].raw(256, i), tiles[b].raw(0, i))
            } else {
                (tiles[a].raw(i, 256), tiles[b].raw(i, 0))
            };
            assert_eq!(left, right, "Original shared edge mismatch");
            edge_pairs += 1;
        }
    }
    assert_eq!(edge_pairs, 1_028);

    let mut samples = 0;
    let mut references = 0;
    for z in 0..65 {
        for x in 0..65 {
            // Native Z is reflected ONCE: source global grid runs40 down to-24.
            let sdk_x = -24 + x as i32;
            let sdk_z = 40 - z as i32;
            let mut observed = false;
            for tile in &tiles {
                let lx = sdk_x - tile.coord[0] * 256;
                let lz = sdk_z - tile.coord[1] * 256;
                if (0..=256).contains(&lx) && (0..=256).contains(&lz) {
                    let expected = sample_y(tile.raw(lx as usize, lz as usize));
                    assert_eq!(
                        scene.terrain.heights[z * 65 + x].to_bits(),
                        expected.to_bits(),
                        "Source height/reflection mismatch at grid{x},{z}"
                    );
                    references += 1;
                    observed = true;
                }
            }
            assert!(observed, "Native sample has no original source tile");
            samples += 1;
        }
    }
    assert_eq!(samples, 4_225);
    assert_eq!(references, 4_356);

    let point = |x: usize, z: usize| {
        [
            (-96 + 4 * x as i32) as f32,
            scene.terrain.heights[z * 65 + x],
            (-160 + 4 * z as i32) as f32,
        ]
    };
    let mut prefix_vertices = 0;
    for z in 0..64 {
        for x in 0..64 {
            // Independently enumerate the declared native topology. This is
            // neither cache::Terrain::vertex nor an assumed Unity diagonal.
            for expected in [
                point(x, z),
                point(x, z + 1),
                point(x + 1, z + 1),
                point(x, z),
                point(x + 1, z + 1),
                point(x + 1, z),
            ] {
                assert_eq!(
                    scene.vertices[prefix_vertices].position.map(f32::to_bits),
                    expected.map(f32::to_bits),
                    "Native terrain prefix mismatch at vertex{prefix_vertices}"
                );
                prefix_vertices += 1;
            }
        }
    }
    assert_eq!(prefix_vertices, 24_576);

    // Reopen only the SAME four known files and recheck exact lengths/hashes.
    // Source changes during all preceding comparisons cannot pass unnoticed.
    for ((_, relative), before) in FILES.iter().zip(&tiles) {
        let after = read_tile(&root, relative, manifest(&scene, relative));
        assert!(
            after == before.bytes,
            "Original heightmap changed during proof"
        );
    }
    println!(
        "Original terrain grid PASS: files=4 bytes_per_file={TILE_BYTES} edge_pairs={edge_pairs} samples={samples} source_references={references} prefix_vertices={prefix_vertices} fingerprints_before_after=4/4"
    );
}
