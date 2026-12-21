//! Author-created native rig scenarios; no original mesh, bind or animation data.

use super::oracle::{self, Expected, ScheduleStats};
use native_engine::rig::{
    Affine, Influences, Pose, PreparedSkin, Skeleton, SkinBinding, SkinOutput, SkinPalette,
};
use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub(super) struct Fixture {
    pub name: String,
    pub palette: Vec<[f32; 16]>,
    pub positions: Vec<[f32; 3]>,
    pub indices: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub engine_positions: Vec<[f32; 3]>,
    pub construction: Value,
    pub hand_first: Option<[f64; 3]>,
}

fn affine(rows: [[f32; 4]; 3]) -> [f32; 16] {
    [
        rows[0][0], rows[1][0], rows[2][0], 0.0, rows[0][1], rows[1][1], rows[2][1], 0.0,
        rows[0][2], rows[1][2], rows[2][2], 0.0, rows[0][3], rows[1][3], rows[2][3], 1.0,
    ]
}
fn identity() -> [f32; 16] {
    Affine::IDENTITY.to_cols()
}
fn translation() -> [f32; 16] {
    affine([[1., 0., 0., 4.], [0., 1., 0., -3.], [0., 0., 1., 2.]])
}
fn asymmetric() -> [f32; 16] {
    affine([
        [2., 0.5, -0.25, 4.],
        [0.25, -1.5, 0.75, -2.],
        [0.5, 0.25, 1.25, 3.],
    ])
}
fn negative() -> [f32; 16] {
    affine([[-2., 0., 0., -1.], [0., 3., 0., 2.], [0., 0., 0.5, -3.]])
}
fn shear() -> [f32; 16] {
    affine([[1., 0.5, 0., 1.], [0., 1., 0.25, -2.], [0.5, 0., 1., 3.]])
}

fn palette(count: usize) -> Vec<[f32; 16]> {
    (0..count)
        .map(|i| {
            affine([
                [1., 0., 0., 2. + (i % 17) as f32 * 0.125],
                [0., 1., 0., (i % 9) as f32 * 0.25 - 1.],
                [0., 0., 1., (i % 5) as f32 * 0.5 - 1.],
            ])
        })
        .collect()
}

fn construct(
    name: &str,
    matrices: Vec<[f32; 16]>,
    count: usize,
    base_indices: [u16; 4],
    base_weights: [f32; 4],
    extra_frame: bool,
    hand_first: Option<[f64; 3]>,
) -> Result<Fixture, String> {
    let p = matrices.len();
    let root = p + 1;
    let mut parents = vec![Some(0); p + 2];
    parents[0] = Some(root);
    parents[root] = None;
    let skeleton = Skeleton::new(&parents).map_err(|e| e.to_string())?;
    let mut local = vec![Affine::IDENTITY; p + 2];
    local[root] =
        Affine::from_trs([-2., 1., 0.5], [0., 0., 0., 1.], [1.; 3]).map_err(|e| e.to_string())?;
    local[0] =
        Affine::from_trs([4., 2., -1.], [0., 0., 0., 1.], [1.; 3]).map_err(|e| e.to_string())?;
    let nodes: Vec<_> = (1..=p).rev().collect();
    for (&node, &matrix) in nodes.iter().zip(&matrices) {
        local[node] = Affine::from_cols(matrix).map_err(|e| e.to_string())?;
    }
    let instance =
        Affine::from_trs([8., -4., 2.], [0., 0., 0., 1.], [1.; 3]).map_err(|e| e.to_string())?;
    let mut pose = Pose::new(skeleton.clone()).map_err(|e| e.to_string())?;
    pose.evaluate(&local, instance).map_err(|e| e.to_string())?;
    let renderer_node_world = pose.world(0).map_err(|e| e.to_string())?;
    let renderer_world = if extra_frame {
        renderer_node_world
            .compose(
                Affine::from_trs([1., -2., 0.5], [0., 0., 0., 1.], [2., 1., 0.5])
                    .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?
    } else {
        renderer_node_world
    };
    let binding = SkinBinding::new(skeleton, 0, &nodes, &vec![Affine::IDENTITY; p])
        .map_err(|e| e.to_string())?;
    let mut skin_palette = SkinPalette::new(binding.clone()).map_err(|e| e.to_string())?;
    skin_palette
        .update_with_renderer(&pose, renderer_world)
        .map_err(|e| e.to_string())?;
    let final_palette: Vec<_> = skin_palette
        .matrices()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|m| m.to_cols())
        .collect();
    oracle::validate_palette(&final_palette)?;
    let positions: Vec<_> = (0..count)
        .map(|i| {
            if name == "identity-one" {
                [1., -2., 3.]
            } else {
                [
                    2. + (i % 7) as f32 * 0.125,
                    -3. + (i % 11) as f32 * 0.125,
                    4. - (i % 13) as f32 * 0.125,
                ]
            }
        })
        .collect();
    let indices = vec![base_indices; count];
    let weights = vec![base_weights; count];
    let influences: Vec<_> = indices
        .iter()
        .zip(&weights)
        .map(|(&indices, &weights)| Influences { indices, weights })
        .collect();
    let mesh = PreparedSkin::new(binding, &positions, &influences).map_err(|e| e.to_string())?;
    let mut output = SkinOutput::new(&mesh).map_err(|e| e.to_string())?;
    mesh.deform_serial(&skin_palette, &mut output)
        .map_err(|e| e.to_string())?;
    let engine_positions = output.positions().map_err(|e| e.to_string())?.to_vec();
    let construction = json!({"skeleton_parents":parents,"renderer_node":0,"palette_nodes":nodes,
        "bind_poses":"identity native authored fixture binds; not original source",
        "instance_world":instance.to_cols(),"renderer_node_world":renderer_node_world.to_cols(),
        "explicit_renderer_world":renderer_world.to_cols(),"explicit_frame_differs_from_node":extra_frame,
        "palette_source":"SkinPalette::matrices().map(Affine::to_cols); captured finalf32",
        "palette_order":"reverseboneinputorder,independentofSkeletontraversal"});
    Ok(Fixture {
        name: name.into(),
        palette: final_palette,
        positions,
        indices,
        weights,
        engine_positions,
        construction,
        hand_first,
    })
}

pub(super) fn fixtures() -> Result<Vec<Fixture>, String> {
    let mut fixtures = Vec::new();
    fixtures.push(construct(
        "identity-one",
        vec![identity()],
        1,
        [0, 65535, 65535, 65535],
        [1., 0., -0., 0.],
        false,
        Some([1., -2., 3.]),
    )?);
    fixtures.push(construct(
        "translation-seventeen",
        vec![translation()],
        17,
        [65535, 0, 65535, 65535],
        [-0., 1., 0., 0.],
        false,
        Some([6., -6., 6.]),
    )?);
    let mut asymmetric_palette = palette(17);
    asymmetric_palette[16] = asymmetric();
    fixtures.push(construct(
        "asymmetric-sixtyfive",
        asymmetric_palette.clone(),
        65,
        [65535, 65535, 16, 65535],
        [0., -0., 1., 0.],
        false,
        Some([5.5, 6., 8.25]),
    )?);
    let mut four = asymmetric_palette;
    four[3] = negative();
    four[7] = translation();
    four[10] = shear();
    fixtures.push(construct(
        "four-influences-513",
        four.clone(),
        513,
        [16, 3, 7, 10],
        [0.125, 0.25, 0.375, 0.25],
        false,
        Some([2.0625, -4.25, 5.03125]),
    )?);
    let mut full = palette(256);
    full[255] = asymmetric();
    full[2] = shear();
    fixtures.push(construct(
        "slot255-repeated-1024",
        full,
        1024,
        [255, 2, 255, 2],
        [0.125, 0.25, 0.125, 0.5],
        false,
        None,
    )?);
    let mut cancellation = palette(17);
    cancellation[0] = affine([[1., 0., 0., 8.], [0., 1., 0., -4.], [0., 0., 1., 2.]]);
    cancellation[1] = affine([[-1., 0., 0., -8.], [0., -1., 0., 4.], [0., 0., -1., -2.]]);
    fixtures.push(construct(
        "singular-blend-zero",
        cancellation,
        17,
        [0, 1, 65535, 65535],
        [0.5, 0.5, -0., 0.],
        false,
        Some([0.; 3]),
    )?);
    let mut moderate = palette(17);
    moderate[0] = affine([[2., 0., 0., 8.], [0., -3., 0., -4.], [0., 0., 0.5, 2.]]);
    moderate[1] = affine([[-2., 0., 0., -7.5], [0., 3., 0., 4.], [0., 0., -0.5, -2.]]);
    fixtures.push(construct(
        "negative-nonuniform-cancellation",
        moderate,
        65,
        [0, 1, 65535, 65535],
        [0.5, 0.5, 0., -0.],
        false,
        Some([0.25, 0., 0.]),
    )?);
    fixtures.push(construct(
        "weight-sum-plus",
        four.clone(),
        17,
        [7, 7, 65535, 65535],
        [0.5, 0.50008, 0., -0.],
        false,
        None,
    )?);
    fixtures.push(construct(
        "weight-sum-minus",
        four.clone(),
        17,
        [65535, 65535, 7, 7],
        [-0., 0., 0.5, 0.49992],
        false,
        None,
    )?);
    fixtures.push(construct(
        "explicit-renderer-relative",
        four,
        65,
        [65535, 65535, 65535, 16],
        [0., -0., 0., 1.],
        true,
        None,
    )?);
    Ok(fixtures)
}

fn words(bytes: impl Iterator<Item = u32>) -> Vec<String> {
    bytes.map(|v| format!("{v:08x}")).collect()
}

fn variants(f: &Fixture, vertex: usize, expected: Expected) -> Value {
    let position = f.positions[vertex];
    let indices = f.indices[vertex];
    let weights = f.weights[vertex];
    let sum: f64 = weights.into_iter().map(f64::from).sum();
    let mut transpose = [0.; 3];
    let mut no_translation = [0.; 3];
    let mut wrong_order = [0.; 3];
    for (&index, &weight) in indices.iter().zip(&weights) {
        if weight != 0.0 {
            let m = &f.palette[usize::from(index)];
            let other = &f.palette[f.palette.len() - 1 - usize::from(index)];
            for c in 0..3 {
                transpose[c] += f64::from(weight)
                    * (0..3)
                        .map(|j| f64::from(m[c * 4 + j]) * f64::from(position[j]))
                        .sum::<f64>();
                no_translation[c] += f64::from(weight)
                    * (0..3)
                        .map(|j| f64::from(m[j * 4 + c]) * f64::from(position[j]))
                        .sum::<f64>();
                wrong_order[c] += f64::from(weight)
                    * ((0..3)
                        .map(|j| f64::from(other[j * 4 + c]) * f64::from(position[j]))
                        .sum::<f64>()
                        + f64::from(other[12 + c]));
            }
        }
    }
    let normalized = expected.xyz.map(|v| v / sum);
    let margin = |v: [f64; 3]| -> f64 {
        (0..3)
            .map(|c| (v[c] - expected.xyz[c]).abs() / expected.t[c])
            .fold(0., f64::max)
    };
    json!({"fixture":f.name,"vertex":vertex,"expected":expected.xyz,"s":expected.s,"t":expected.t,
        "transposed_matrix_fraction":margin(transpose),"forgotten_translation_fraction":margin(no_translation),
        "geometric_w_zero_fraction":margin(no_translation),"normalized_weights_fraction":margin(normalized),
        "homogeneous_division_fraction":margin(normalized),"wrong_palette_order_fraction":margin(wrong_order)})
}

pub(super) fn snapshot(fixtures: &[Fixture]) -> Result<Value, String> {
    if fixtures.is_empty() || fixtures.len() > 16 {
        return Err("fixture count".into());
    }
    let raw_readback = fixtures
        .len()
        .checked_mul(2 * 1024 * 16)
        .ok_or("readback overflow")?;
    if raw_readback > 4 * 1024 * 1024 {
        return Err("readback budget".into());
    }
    let mut records = Vec::new();
    let mut controls = Vec::new();
    for f in fixtures {
        if !(1..=1024).contains(&f.positions.len())
            || f.indices.len() != f.positions.len()
            || f.weights.len() != f.positions.len()
            || f.engine_positions.len() != f.positions.len()
        {
            return Err("fixture vertex counts".into());
        }
        oracle::validate_palette(&f.palette)?;
        let mut expected = Vec::new();
        let mut stats = ScheduleStats::default();
        // Input ranges describe ALL uploaded words, including unused palette
        // slots; arithmetic ranges below describe only active computations.
        for &value in f
            .palette
            .iter()
            .flatten()
            .chain(f.positions.iter().flatten())
            .chain(f.weights.iter().flatten())
        {
            stats.input(value);
        }
        let mut s_min = f64::INFINITY;
        let mut s_max = 0.0f64;
        let mut t_min = f64::INFINITY;
        let mut t_max = 0.0f64;
        for i in 0..f.positions.len() {
            let e = oracle::evaluate(
                &f.palette,
                f.positions[i],
                f.indices[i].map(u32::from),
                f.weights[i],
            )?;
            stats.merge(&oracle::preflight(
                &f.palette,
                f.positions[i],
                f.indices[i].map(u32::from),
                f.weights[i],
            )?);
            for c in 0..3 {
                s_min = s_min.min(e.s[c]);
                s_max = s_max.max(e.s[c]);
                t_min = t_min.min(e.t[c]);
                t_max = t_max.max(e.t[c]);
                if (f64::from(f.engine_positions[i][c]) - e.xyz[c]).abs() > e.t[c] {
                    return Err(format!(
                        "engine disagrees with independent reference {} vertex{i} coordinate{c}",
                        f.name
                    ));
                }
            }
            if i == 0 {
                if let Some(hand) = f.hand_first
                    && e.xyz != hand
                {
                    return Err(format!(
                        "hand anchor {}: {:?} versus {hand:?}",
                        f.name, e.xyz
                    ));
                }
                controls.push(variants(f, 0, e));
            }
            expected.push(e.frozen());
        }
        let palette_words = words(f.palette.iter().flatten().map(|v| v.to_bits()));
        let mut vertex_words = Vec::new();
        for i in 0..f.positions.len() {
            vertex_words.extend(words(
                f.positions[i].into_iter().chain([0.]).map(f32::to_bits),
            ));
            vertex_words.extend(words(f.indices[i].into_iter().map(u32::from)));
            vertex_words.extend(words(f.weights[i].into_iter().map(f32::to_bits)));
        }
        records.push(
            json!({"name":f.name,"vertex_count":f.positions.len(),"palette_count":f.palette.len(),
            "header_words":words([1,f.positions.len() as u32,f.palette.len() as u32,0].into_iter()),
            "palette_words":palette_words,"vertex_words":vertex_words,"expected":expected,
            "ranges":{"schedule":stats,"s_min":s_min,"s_max":s_max,"t_min":t_min,"t_max":t_max},
            "construction":f.construction,"hand_first":f.hand_first}),
        );
    }
    let designated = [
        ("asymmetric-sixtyfive", "transposed_matrix_fraction"),
        ("translation-seventeen", "forgotten_translation_fraction"),
        ("translation-seventeen", "geometric_w_zero_fraction"),
        ("weight-sum-plus", "normalized_weights_fraction"),
        ("weight-sum-minus", "homogeneous_division_fraction"),
        ("asymmetric-sixtyfive", "wrong_palette_order_fraction"),
    ];
    for (name, variant) in designated {
        let control = controls
            .iter()
            .find(|c| c["fixture"] == name)
            .ok_or("missing control")?;
        if control[variant].as_f64().ok_or("missing margin")? <= 10. {
            return Err(format!("weak discrimination {name}/{variant}: {control}"));
        }
    }
    Ok(
        json!({"schema":"gpu012-native-position-independent-v1","task":"GPU-012","domain":oracle::domain(),
        "criterion":oracle::criterion(),"fixture_count":fixtures.len(),"vertex_count":fixtures.iter().map(|f|f.positions.len()).sum::<usize>(),
        "aggregate_raw_readback_bytes_including_repeats":raw_readback,"fixtures":records,"discrimination":controls,
        "expected_provenance":"independent f64 scalar evaluation of final f32 upload words; engine result additionalTcrosscheck,neverexpectedsource",
        "hand_anchors":"identity[1,-2,3];translation[6,-6,6];asymmetric[5.5,6,8.25];four[2.0625,-4.25,5.03125];singular[0,0,0];cancellation[.25,0,0]"}),
    )
}
