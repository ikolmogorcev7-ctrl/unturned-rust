//! Small, authored fixtures shared by CPU bridge unit and CLI tests.
use native_assets::{
    cache::character::{
        CacheInput, DeclaredProvenance, ManifestInput, NodeInput, SkinInput, SubmeshInput,
    },
    rig_source::ObjectIdentity,
};

fn object(path_id: i64, class_id: i32) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: "bridge.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [17; 32],
    }
}

fn node(id: i64, parent: Option<u32>, t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> NodeInput {
    NodeInput {
        transform: object(10 + id, 4),
        owner: object(20 + id, 1),
        parent,
        translation_bits: t.map(f32::to_bits),
        rotation_bits: q.map(f32::to_bits),
        scale_bits: s.map(f32::to_bits),
    }
}

fn submesh(ordinal: u32, start: u32, count: u32) -> SubmeshInput {
    SubmeshInput {
        ordinal,
        output_start: start,
        output_count: count,
        first_byte: 0,
        index_count: count,
        topology: 0,
        base_vertex: 0,
        first_vertex: 0,
        vertex_count: 3,
    }
}

fn skin(four: bool) -> SkinInput {
    let rows = [
        [
            1.0_f32, 0., 2., 1., 0., 2., 0., -1., 0., 1., 1., 3., 0., 0., 0., 1.,
        ],
        [
            1., 0., 0., 0., 0., 1., 0., 2., 0., 0., 1., -1., 0., 0., 0., 1.,
        ],
    ];
    let positions = [[1.0_f32, 2., 3.], [-1., 0.5, 0.], [0., -3., 2.]];
    let id = i64::from(four);
    let (weights, slots) = if four {
        (
            [0.125_f32, 0.125, 0.75, -0.].repeat(3),
            [0, 0, 1, 1].repeat(3),
        )
    } else {
        (
            vec![0.25_f32, 0.75, 1., -0., 0.5, 0.5],
            vec![0, 1, 1, 0, 1, 0],
        )
    };
    SkinInput {
        renderer: object(30 + id, 137),
        mesh: object(40 + id, 43),
        renderer_node: u32::from(four),
        root_bone_node: 3,
        palette_nodes: vec![1, 0],
        bind_rows_bits: rows.map(|row| row.map(f32::to_bits)).to_vec(),
        positions_bits: positions.map(|p| p.map(f32::to_bits)).to_vec(),
        influence_dimension: if four { 4 } else { 2 },
        weight_bits: weights.into_iter().map(f32::to_bits).collect(),
        palette_slots: slots,
        source_index_count: 3,
        // Two output ranges refer to the same source indices, separated by an empty range.
        triangle_indices: vec![2, 0, 1, 2, 0, 1],
        submeshes: vec![submesh(0, 0, 3), submesh(1, 3, 0), submesh(2, 3, 3)],
    }
}

pub(crate) fn fixture() -> CacheInput {
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let identity = [0., 0., 0., 1.];
    CacheInput {
        provenance: DeclaredProvenance {
            rig_content: [1; 32],
            graph: [2; 32],
            geometry: [3; 32],
        },
        sources: vec![ManifestInput {
            path: "fixtures/bridge.assets".into(),
            bytes: 4096,
            sha256: [5; 32],
        }],
        nodes: vec![
            node(
                0,
                Some(3),
                [1., -3., 2.],
                [half, 0., 0., half],
                [1., 2., -1.],
            ),
            node(1, Some(3), [-1., 2., 1.], identity, [1.; 3]),
            node(2, None, [7., -2., 5.], identity, [1.; 3]),
            node(3, None, [2., 1., -3.], [0., half, 0., half], [-2., 3., 4.]),
        ],
        skins: vec![skin(false), skin(true)],
    }
}
