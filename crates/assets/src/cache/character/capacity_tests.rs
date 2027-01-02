use super::*;
use std::io::{self, Write};

fn largest_shape() -> CacheInput {
    let mut input = super::model_tests::fixture(4);
    let original_node = input.nodes[0].clone();
    input.nodes = (0..MAX_NODES)
        .map(|ordinal| {
            let mut node = original_node.clone();
            node.transform.path_id = -10 - 2 * ordinal as i64;
            node.owner.path_id = 11 + 2 * ordinal as i64;
            node.parent = ordinal.checked_sub(1).map(|parent| parent as u32);
            node
        })
        .collect();
    input
        .sources
        .extend((1..MAX_SOURCES).map(|ordinal| ManifestInput {
            path: format!("bundles/unused{ordinal:02}.assets"),
            bytes: 1,
            sha256: [ordinal as u8; 32],
        }));
    let mut first = input.skins.pop().unwrap();
    first.renderer.path_id = 100_000;
    first.mesh.path_id = 100_001;
    first.renderer_node = 0;
    first.root_bone_node = (MAX_NODES - 1) as u32;
    first.palette_nodes = (0..MAX_PALETTE as u32).collect();
    first.bind_rows_bits = vec![first.bind_rows_bits[0]; MAX_PALETTE];
    first.positions_bits = vec![[0; 3]; MAX_VERTICES];
    first.weight_bits = vec![0; MAX_VERTICES * 4];
    for weights in first.weight_bits.as_chunks_mut::<4>().0 {
        weights[0] = 1.0f32.to_bits();
    }
    first.palette_slots = [255, 0, 5, 255].repeat(MAX_VERTICES);
    first.source_index_count = MAX_INDICES as u32;
    first.triangle_indices = (0..MAX_INDICES)
        .map(|index| (index % MAX_VERTICES) as u32)
        .collect();
    let per_submesh = (MAX_INDICES / MAX_SUBMESHES) as u32;
    first.submeshes = (0..MAX_SUBMESHES as u32)
        .map(|ordinal| SubmeshInput {
            ordinal,
            output_start: ordinal * per_submesh,
            output_count: per_submesh,
            first_byte: ordinal * per_submesh * 2,
            index_count: per_submesh,
            topology: 0,
            base_vertex: 0,
            first_vertex: 0,
            vertex_count: MAX_VERTICES as u32,
        })
        .collect();
    let mut second = first.clone();
    second.renderer.path_id = 100_002;
    second.mesh.path_id = 100_003;
    second.renderer_node = 1;
    input.skins = vec![first, second];
    input
}

#[derive(Default)]
struct CountWriter(usize);
impl Write for CountWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self.0.checked_add(bytes.len()).unwrap();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn maximum_shape_has_independently_counted_wire_length_and_roundtrips() {
    let input = largest_shape();
    assert_eq!(input.sources.len(), 16);
    assert_eq!(input.nodes.len(), 256);
    assert_eq!(input.skins.len(), 2);
    assert_eq!(numeric_bytes(&input).unwrap(), 5_646_656);
    assert!(owned_bytes(&input).unwrap() <= MAX_OWNED_BYTES);

    // Independent wire-width sum: headers/tags/provenance/root counts, source
    // strings/framing, all full identities, node words, skin scalar/count
    // framing and the seven flat numeric skin vectors. No production encoder
    // or size-calculator function supplies the expected result.
    let expected = 48
        + 4
        + 96
        + 12
        + input
            .sources
            .iter()
            .map(|source| 44 + source.path.len())
            .sum::<usize>()
        + (2 * 256 + 2 * 2) * (56 + "synthetic.assets".len())
        + 256 * 44
        + 2 * (8 + 1 + 4 + 7 * 4)
        + 5_600_000
        + 2 * 256 * (4 + 64)
        + 2 * 8 * 36;
    assert_eq!(expected, 5_685_123);
    let cache = PositionOnlyCharacterCache::try_new(input).unwrap();
    let mut counter = CountWriter::default();
    write_to(&cache, &mut counter).unwrap();
    assert_eq!(counter.0, expected);
    assert!(counter.0 < MAX_FILE_BYTES);

    let mut encoded = Vec::new();
    encoded.try_reserve_exact(expected).unwrap();
    write_to(&cache, &mut encoded).unwrap();
    assert_eq!(encoded.len(), expected);
    let decoded = from_bytes(&encoded, Some(*cache.generation())).unwrap();
    assert!(
        cache.data() == decoded.data(),
        "Synthetic maximum shape changed"
    );
    assert!(owned_bytes(decoded.data()).unwrap() <= MAX_OWNED_BYTES);
    assert_eq!(decoded.generation(), cache.generation());
}

#[test]
fn source_manifest_admits_all_four_accepted_file_sizes_without_reading_them() {
    let mut input = super::model_tests::fixture(2);
    input.sources[0].bytes = 64_059_360;
    for (ordinal, bytes) in [910_192, 348_012, 117_317_144].into_iter().enumerate() {
        input.sources.push(ManifestInput {
            path: format!("bundles/declared{ordinal}.assets"),
            bytes,
            sha256: [ordinal as u8; 32],
        });
    }
    assert_eq!(
        input.sources.iter().map(|source| source.bytes).sum::<u64>(),
        182_634_708
    );
    assert!(
        input
            .sources
            .iter()
            .all(|source| source.bytes <= 128 * 1024 * 1024)
    );
    assert!(PositionOnlyCharacterCache::try_new(input).is_ok());
}

#[test]
fn maximum_shape_and_full_string_budget_have_an_exact_bounded_wire_size() {
    let mut input = largest_shape();
    // A longer shared declared filename expands all 516 identities. Additional
    // unused manifest paths consume the remaining string allowance without
    // changing graph/skin shape, identity association or any numeric arrays.
    let filename = format!("{}.assets", "x".repeat(93));
    assert_eq!(filename.len(), 100);
    let mut path = String::new();
    path.try_reserve_exact(8 + filename.len()).unwrap();
    path.push_str("bundles/");
    path.push_str(&filename);
    input.sources[0].path = path;
    for node in &mut input.nodes {
        node.transform.serialized_file = filename.clone();
        node.owner.serialized_file = filename.clone();
    }
    for skin in &mut input.skins {
        skin.renderer.serialized_file = filename.clone();
        skin.mesh.serialized_file = filename.clone();
    }
    let mut strings = input
        .sources
        .iter()
        .map(|source| source.path.len())
        .sum::<usize>()
        + (2 * MAX_NODES + 2 * MAX_SKINS) * filename.len();
    for source in input.sources.iter_mut().skip(1) {
        let extra = (MAX_STRING_BYTES - strings).min(MAX_STRING - source.path.len());
        let mut path = String::new();
        path.try_reserve_exact(source.path.len() + extra).unwrap();
        path.push_str("bundles/");
        for _ in 0..extra {
            path.push('p');
        }
        path.push_str(&source.path[8..]);
        source.path = path;
        strings += extra;
    }
    assert_eq!(strings, MAX_STRING_BYTES);
    let cache = PositionOnlyCharacterCache::try_new(input).unwrap();
    let mut counter = CountWriter::default();
    write_to(&cache, &mut counter).unwrap();
    // Same exact fixed-width numeric/container maximum as the previous test,
    // with the entire variable-string allowance rather than only8625bytes.
    assert_eq!(counter.0, 5_685_123 + (65_536 - 8_625));
    assert_eq!(counter.0, 5_742_034);
    assert!(counter.0 < MAX_FILE_BYTES);
}
