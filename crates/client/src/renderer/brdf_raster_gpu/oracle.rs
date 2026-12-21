//! Independent host raster math. No shader/compute/readback is read here.
//! The final BRDF is evaluated by the immutable accepted GPU009 f64 oracle.

use super::super::brdf_reference::{self, Input};
use super::fixtures::{Camera, Fixture, Vertex};
use serde::Serialize;
use serde_json::{Value, json};

pub(super) const MAX_FIXTURES: usize = 16;
pub(super) const MAX_DIMENSION: u32 = 256;
pub(super) const MAX_VERTICES: usize = 256;
pub(super) const MAX_TRIANGLES: usize = 256;
pub(super) const MAX_SAMPLES: usize = 256;
pub(super) const MAX_READBACK_BYTES: usize = 4 * 1024 * 1024;
pub(super) const BOUNDARY_BAND_PIXELS: f64 = 2.0;
// Frozen before any GPU execution. See gpu011/RASTER_CRITERION.md.
pub(super) const RGB_ABSOLUTE: f64 = 5e-4;
pub(super) const RGB_RELATIVE: f64 = 2e-3;
pub(super) const DIAGNOSTIC_ABSOLUTE: f64 = 1e-3;
pub(super) const DIAGNOSTIC_RELATIVE: f64 = 1e-4;

pub(super) fn allowed_error(pass: usize, expected: f64) -> f64 {
    if pass == 0 {
        RGB_ABSOLUTE + RGB_RELATIVE * expected.abs()
    } else {
        DIAGNOSTIC_ABSOLUTE + DIAGNOSTIC_RELATIVE * expected.abs()
    }
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Budgets {
    pub vertex_bytes: usize,
    pub index_bytes: usize,
    pub attachment_bytes: usize,
    pub staging_bytes: usize,
    pub raw_readback_bytes: usize,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Sample {
    pub pixel: [u32; 2],
    pub triangle: usize,
    pub lambda: [f64; 3],
    pub clip_w: [f64; 3],
    pub world_position: [f64; 3],
    pub normal: [f64; 3],
    pub view: [f64; 3],
    pub rgb: [f64; 3],
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct PreparedFixture {
    pub fixture: Fixture,
    pub samples: Vec<Sample>,
    pub clear_pixels: Vec<[u32; 2]>,
    pub budgets: Budgets,
}

type V3 = [f64; 3];
type Screen = [[f64; 2]; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn unit(v: V3) -> Result<V3, String> {
    let length2 = dot(v, v);
    if !length2.is_finite() || length2 <= 1e-10 {
        return Err("zero/nonfinite direction".into());
    }
    Ok(v.map(|x| x / length2.sqrt()))
}

fn f64v(v: [f32; 3]) -> V3 {
    v.map(f64::from)
}

fn finite_camera(c: &Camera) -> bool {
    c.eye
        .into_iter()
        .chain(c.target)
        .chain(c.up)
        .chain([c.vertical_fov_radians, c.near, c.far])
        .all(f32::is_finite)
}

fn cross3(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

// Independent scalar f64 derivation of the declared RH camera/projection. No
// glam math or uploaded matrix is used by this convention cross-check.
fn declared_matrix(f: &Fixture) -> Result<[f64; 16], String> {
    let c = &f.camera;
    let eye = f64v(c.eye);
    let forward = unit(sub(f64v(c.target), eye))?;
    let right = unit(cross3(forward, f64v(c.up)))?;
    let up = cross3(right, forward);
    let view = [
        right[0],
        up[0],
        -forward[0],
        0.0,
        right[1],
        up[1],
        -forward[1],
        0.0,
        right[2],
        up[2],
        -forward[2],
        0.0,
        -dot(right, eye),
        -dot(up, eye),
        dot(forward, eye),
        1.0,
    ];
    let focal = 1.0 / (f64::from(c.vertical_fov_radians) * 0.5).tan();
    let near = f64::from(c.near);
    let far = f64::from(c.far);
    let depth = far / (near - far);
    let projection = [
        focal / (f64::from(f.width) / f64::from(f.height)),
        0.0,
        0.0,
        0.0,
        0.0,
        focal,
        0.0,
        0.0,
        0.0,
        0.0,
        depth,
        -1.0,
        0.0,
        0.0,
        near * depth,
        0.0,
    ];
    Ok(std::array::from_fn(|i| {
        let row = i % 4;
        let col = i / 4;
        (0..4)
            .map(|k| projection[k * 4 + row] * view[col * 4 + k])
            .sum()
    }))
}

pub(super) fn checked_raw_bytes(
    width: usize,
    height: usize,
    passes: usize,
) -> Result<usize, String> {
    width
        .checked_mul(height)
        .and_then(|v| v.checked_mul(16))
        .and_then(|v| v.checked_mul(passes))
        .ok_or_else(|| "readback count/product overflow".into())
}

pub(super) fn checked_geometry_bytes(
    vertices: usize,
    indices: usize,
) -> Result<(usize, usize), String> {
    let vertex = vertices
        .checked_mul(24)
        .ok_or("vertex count/product overflow")?;
    let index = indices
        .checked_mul(4)
        .ok_or("index count/product overflow")?;
    Ok((vertex, index))
}

fn clip(matrix: [f32; 16], p: [f32; 3]) -> [f64; 4] {
    let p = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2]), 1.0];
    std::array::from_fn(|row| {
        (0..4)
            .map(|column| f64::from(matrix[column * 4 + row]) * p[column])
            .sum()
    })
}

fn screen_from_clip(c: [f64; 4], width: u32, height: u32) -> [f64; 2] {
    [
        (c[0] / c[3] + 1.0) * f64::from(width) * 0.5,
        // Exactly the ONE default Naga SPIR-V clip-Y adjustment.
        (-c[1] / c[3] + 1.0) * f64::from(height) * 0.5,
    ]
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn delta(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn length(v: [f64; 2]) -> f64 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

fn barycentric(screen: Screen, p: [f64; 2]) -> Result<[f64; 3], String> {
    let determinant = cross(delta(screen[1], screen[0]), delta(screen[2], screen[0]));
    if !determinant.is_finite() || determinant.abs() < 1e-7 {
        return Err("degenerate screen triangle".into());
    }
    let b = cross(delta(p, screen[0]), delta(screen[2], screen[0])) / determinant;
    let c = cross(delta(screen[1], screen[0]), delta(p, screen[0])) / determinant;
    Ok([1.0 - b - c, b, c])
}

fn edge_distances(screen: Screen, lambda: [f64; 3]) -> [f64; 3] {
    let area2 = cross(delta(screen[1], screen[0]), delta(screen[2], screen[0])).abs();
    std::array::from_fn(|i| {
        lambda[i] * area2 / length(delta(screen[(i + 1) % 3], screen[(i + 2) % 3]))
    })
}

fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let ab = delta(b, a);
    let ap = delta(p, a);
    let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1])).clamp(0.0, 1.0);
    length([ap[0] - t * ab[0], ap[1] - t * ab[1]])
}

fn interpolate(values: [V3; 3], weights: [f64; 3]) -> V3 {
    std::array::from_fn(|lane| (0..3).map(|i| weights[i] * values[i][lane]).sum())
}

fn evaluate_sample(
    f: &Fixture,
    pixel: [u32; 2],
    triangle: usize,
    vertices: [Vertex; 3],
    screen: Screen,
    clip_w: [f64; 3],
) -> Result<Sample, String> {
    let lambda = barycentric(
        screen,
        [f64::from(pixel[0]) + 0.5, f64::from(pixel[1]) + 0.5],
    )?;
    let inverse_weights = std::array::from_fn::<_, 3, _>(|i| lambda[i] / clip_w[i]);
    let denominator: f64 = inverse_weights.iter().sum();
    if !denominator.is_finite() || denominator.abs() < 1e-8 {
        return Err("singular interpolation denominator".into());
    }
    let weights = inverse_weights.map(|w| w / denominator);
    let world_position = interpolate(vertices.map(|v| f64v(v.position)), weights);
    let normal = unit(interpolate(vertices.map(|v| f64v(v.normal)), weights))?;
    let view = unit(sub(f64v(f.eye), world_position))?;
    let light = unit(f64v(f.light_direction))?;
    if dot(
        std::array::from_fn(|i| light[i] + view[i]),
        std::array::from_fn(|i| light[i] + view[i]),
    ) <= 0.01
    {
        return Err("near-singular positive half vector".into());
    }
    // Expanded uploaded f32 L is renormalized ONLY for the strict f64 oracle's
    // 1e-12 unit-input policy. GPU receives the recorded raw f32 vector. Its
    // <=f32-quantization difference is charged in the frozen numerical budget.
    let trace = brdf_reference::evaluate(Input {
        normal,
        light_direction: light,
        view_direction: view,
        albedo: f64v(f.albedo),
        specular: f64v(f.specular),
        smoothness: f64::from(f.smoothness),
        light_rgb: f64v(f.light_rgb),
        indirect_diffuse: f64v(f.indirect_diffuse),
    })
    .map_err(|e| format!("BRDF reference: {e:?}"))?;
    Ok(Sample {
        pixel,
        triangle,
        lambda,
        clip_w,
        world_position,
        normal,
        view,
        rgb: trace.rgb,
    })
}

fn validate(f: &Fixture) -> Result<Budgets, String> {
    if f.name.is_empty() || f.name.len() > 96 {
        return Err("fixture name limit".into());
    }
    if f.width == 0 || f.height == 0 || f.width > MAX_DIMENSION || f.height > MAX_DIMENSION {
        return Err("dimension limit".into());
    }
    if f.vertices.len() < 3 || f.vertices.len() > MAX_VERTICES {
        return Err("vertex count limit".into());
    }
    if f.indices.is_empty()
        || !f.indices.len().is_multiple_of(3)
        || f.indices.len() / 3 > MAX_TRIANGLES
    {
        return Err("index/triangle count limit".into());
    }
    let (vertex_bytes, index_bytes) = checked_geometry_bytes(f.vertices.len(), f.indices.len())?;
    let attachment_bytes = checked_raw_bytes(f.width as usize, f.height as usize, 1)?;
    let raw_readback_bytes = checked_raw_bytes(f.width as usize, f.height as usize, 4)?;
    if raw_readback_bytes > MAX_READBACK_BYTES {
        return Err("readback budget".into());
    }
    if !finite_camera(&f.camera)
        || !f.view_projection.into_iter().all(f32::is_finite)
        || !f
            .eye
            .into_iter()
            .chain(f.albedo)
            .chain(f.specular)
            .chain(f.light_direction)
            .chain(f.light_rgb)
            .chain(f.indirect_diffuse)
            .chain([f.smoothness])
            .all(f32::is_finite)
    {
        return Err("nonfinite fixture".into());
    }
    if f.camera.eye != f.eye
        || !(0.0..std::f32::consts::PI).contains(&f.camera.vertical_fov_radians)
        || f.camera.near <= 0.0
        || f.camera.far <= f.camera.near
    {
        return Err("camera declaration".into());
    }
    unit(sub(f64v(f.eye), f64v(f.camera.target)))?;
    unit(f64v(f.camera.up))?;
    let independent_matrix = declared_matrix(f)?;
    if independent_matrix
        .iter()
        .zip(f.view_projection)
        .any(|(a, b)| (*a - f64::from(b)).abs() > 2e-6)
    {
        return Err(
            "uploaded matrix disagrees with independently declared camera convention".into(),
        );
    }
    if !(0.0..=1.0).contains(&f.smoothness)
        || f.albedo
            .into_iter()
            .chain(f.specular)
            .any(|v| !(0.0..=1.0).contains(&v))
        || f.light_rgb
            .into_iter()
            .chain(f.indirect_diffuse)
            .any(|v| !(0.0..=16.0).contains(&v))
    {
        return Err("material/light range".into());
    }
    if (dot(f64v(f.light_direction), f64v(f.light_direction)) - 1.0).abs() > 2e-6 {
        return Err("nonunit uploaded light".into());
    }
    for v in &f.vertices {
        if !v.position.into_iter().chain(v.normal).all(f32::is_finite) {
            return Err("nonfinite vertex".into());
        }
        unit(f64v(v.normal))?;
        unit(sub(f64v(f.eye), f64v(v.position)))?;
        let c = clip(f.view_projection, v.position);
        if !c.into_iter().all(f64::is_finite)
            || c[3] <= 1e-4
            || c[0].abs() >= c[3]
            || c[1].abs() >= c[3]
            || c[2] <= 0.0
            || c[2] >= c[3]
        {
            return Err("clipped/out-of-view geometry".into());
        }
    }
    for &index in &f.indices {
        if usize::try_from(index).map_err(|_| "index overflow")? >= f.vertices.len() {
            return Err("out-of-range index".into());
        }
    }
    for tri in f.indices.as_chunks::<3>().0 {
        let vertices = [
            f.vertices[tri[0] as usize],
            f.vertices[tri[1] as usize],
            f.vertices[tri[2] as usize],
        ];
        for i in 0..3 {
            for j in i + 1..3 {
                if dot(f64v(vertices[i].normal), f64v(vertices[j].normal)) <= 0.0 {
                    return Err("opposed/zero interpolated normals".into());
                }
            }
        }
        let screen = vertices
            .map(|v| screen_from_clip(clip(f.view_projection, v.position), f.width, f.height));
        barycentric(screen, screen[0])?;
    }
    Ok(Budgets {
        vertex_bytes,
        index_bytes,
        attachment_bytes,
        staging_bytes: raw_readback_bytes,
        raw_readback_bytes,
    })
}

pub(super) fn prepare(fixtures: &[Fixture]) -> Result<Vec<PreparedFixture>, String> {
    if fixtures.is_empty() || fixtures.len() > MAX_FIXTURES {
        return Err("fixture count limit".into());
    }
    let budgets: Vec<_> = fixtures.iter().map(validate).collect::<Result<_, _>>()?;
    let aggregate = budgets.iter().try_fold(0usize, |total, b| {
        total
            .checked_add(b.raw_readback_bytes)
            .ok_or("aggregate overflow")
    })?;
    if aggregate > MAX_READBACK_BYTES {
        return Err("aggregate four-pass readback budget".into());
    }
    fixtures
        .iter()
        .zip(budgets)
        .map(|(f, budgets)| {
            let triangles: Vec<_> = f
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|tri| {
                    let vertices = [
                        f.vertices[tri[0] as usize],
                        f.vertices[tri[1] as usize],
                        f.vertices[tri[2] as usize],
                    ];
                    let clips = vertices.map(|v| clip(f.view_projection, v.position));
                    let screens = clips.map(|c| screen_from_clip(c, f.width, f.height));
                    (vertices, screens, clips.map(|c| c[3]))
                })
                .collect();
            let mut interior = Vec::new();
            let mut clear_pixels = Vec::new();
            for y in 0..f.height {
                for x in 0..f.width {
                    let pixel = [x, y];
                    let p = [f64::from(x) + 0.5, f64::from(y) + 0.5];
                    let mut covered = false;
                    let mut safely_outside = true;
                    for (triangle, &(vertices, screens, clip_w)) in triangles.iter().enumerate() {
                        let lambda = barycentric(screens, p)?;
                        if lambda.into_iter().all(|l| l >= 0.0) {
                            covered = true;
                            if edge_distances(screens, lambda)
                                .into_iter()
                                .all(|d| d >= BOUNDARY_BAND_PIXELS)
                            {
                                interior.push(evaluate_sample(
                                    f, pixel, triangle, vertices, screens, clip_w,
                                )?);
                            }
                        }
                        if (0..3).any(|i| {
                            segment_distance(p, screens[i], screens[(i + 1) % 3])
                                < BOUNDARY_BAND_PIXELS
                        }) {
                            safely_outside = false;
                        }
                    }
                    if !covered && safely_outside {
                        clear_pixels.push(pixel);
                    }
                }
            }
            if interior.is_empty() || clear_pixels.is_empty() {
                return Err("no safe interior/clear samples".into());
            }
            // Deterministic thinning is independent of GPU output. All clear pixels
            // remain checked; only interior samples have the contract's256 cap.
            let samples = if interior.len() <= MAX_SAMPLES {
                interior
            } else {
                (0..MAX_SAMPLES)
                    .map(|i| interior[i * interior.len() / MAX_SAMPLES].clone())
                    .collect()
            };
            Ok(PreparedFixture {
                fixture: f.clone(),
                samples,
                clear_pixels,
                budgets,
            })
        })
        .collect()
}

pub(super) fn snapshot(prepared: &[PreparedFixture]) -> Value {
    json!({
        "schema": "gpu011-raster-independent-cpu-v1",
        "coordinates": "NativeWorld; column-major uploaded f32 matrix; ONE Naga clipY flip; positive viewport; pixel centers",
        "boundary_band_pixels": BOUNDARY_BAND_PIXELS,
        "clear": super::fixtures::CLEAR,
        "criterion": {"rgb_absolute":RGB_ABSOLUTE,"rgb_relative":RGB_RELATIVE,"diagnostic_absolute":DIAGNOSTIC_ABSOLUTE,"diagnostic_relative":DIAGNOSTIC_RELATIVE,"alpha_and_clear":"exact f32 bits"},
        "light_oracle_policy":"renormalize expanded uploadedf32 L for immutable f64 oracle strict unit validation; GPU L stays rawf32; difference included in criterion",
        "sensitivity": sensitivity(prepared),
        "fixtures": prepared,
        "quantized_inputs": prepared.iter().map(|p| json!({
            "name":p.fixture.name,
            "control_pixel":p.samples[0].pixel,
            "uploaded_light_length_squared":dot(f64v(p.fixture.light_direction),f64v(p.fixture.light_direction)),
            "strict_f64_oracle_light":unit(f64v(p.fixture.light_direction)).expect("prepared light"),
            "independent_declared_camera_matrix":declared_matrix(&p.fixture).expect("prepared camera"),
            "uniform_words":p.fixture.uniform_bytes().as_chunks::<4>().0.iter().map(|b|format!("{:08x}",u32::from_le_bytes(*b))).collect::<Vec<_>>(),
            "vertex_words":p.fixture.vertex_bytes().as_chunks::<4>().0.iter().map(|b|format!("{:08x}",u32::from_le_bytes(*b))).collect::<Vec<_>>(),
            "indices":p.fixture.indices,
        })).collect::<Vec<_>>()
    })
}

/// A pre-GPU sensitivity experiment, not a normative GPU arithmetic bound.
/// Models independently move each projected endpoint by +/-one1/256 pixel,
/// keeping the sample point fixed. This is separate from the accepted f64 BRDF
/// oracle and covers interpolation sensitivity missing from compute calibration.
pub(super) fn sensitivity(prepared: &[PreparedFixture]) -> Value {
    let mut maximum = 0.0f64;
    let mut worst = json!(null);
    let mut comparisons = 0usize;
    let mut pass_fractions = [0.0f64; 4];
    let mut pass_absolute_errors = [0.0f64; 4];
    for p in prepared {
        for sample in &p.samples {
            let i = sample.triangle * 3;
            let vertices = [
                p.fixture.vertices[p.fixture.indices[i] as usize],
                p.fixture.vertices[p.fixture.indices[i + 1] as usize],
                p.fixture.vertices[p.fixture.indices[i + 2] as usize],
            ];
            let clips = vertices.map(|v| clip(p.fixture.view_projection, v.position));
            let screens = clips.map(|c| screen_from_clip(c, p.fixture.width, p.fixture.height));
            let mut models = Vec::new();
            for endpoint in 0..3 {
                for coordinate in 0..2 {
                    for sign in [-1.0, 1.0] {
                        let mut perturbed = screens;
                        perturbed[endpoint][coordinate] += sign / 256.0;
                        models.push((
                            perturbed,
                            clips.map(|c| c[3]),
                            format!("endpoint{endpoint}/coordinate{coordinate}/sign{sign}"),
                        ));
                    }
                }
            }
            // All64corners of six endpoint-coordinate perturbations. Unlike
            // the12one-coordinate experiments, these include simultaneous
            // motion of every projected endpoint in opposing directions.
            for corner in 0..64 {
                let mut perturbed = screens;
                for (endpoint, point) in perturbed.iter_mut().enumerate() {
                    for (coordinate, value) in point.iter_mut().enumerate() {
                        *value += if corner & (1 << (endpoint * 2 + coordinate)) == 0 {
                            -1.0 / 256.0
                        } else {
                            1.0 / 256.0
                        };
                    }
                }
                models.push((
                    perturbed,
                    clips.map(|c| c[3]),
                    format!("screen-corner{corner}"),
                ));
            }
            // Eight relative binary32 unit-roundoff units in each W (all
            // eight sign combinations), independently of endpoint snapping.
            for corner in 0..8 {
                let w = std::array::from_fn(|endpoint| {
                    clips[endpoint][3]
                        * (1.0
                            + if corner & (1 << endpoint) == 0 {
                                -8.0 * 2f64.powi(-24)
                            } else {
                                8.0 * 2f64.powi(-24)
                            })
                });
                models.push((screens, w, format!("clipW-corner{corner}")));
            }
            for (perturbed, w, model) in models {
                let value = evaluate_sample(
                    &p.fixture,
                    sample.pixel,
                    sample.triangle,
                    vertices,
                    perturbed,
                    w,
                )
                .expect("safe sensitivity geometry");
                for pass in 0..4 {
                    let expected = [
                        sample.rgb,
                        sample.world_position,
                        sample.normal,
                        sample.view,
                    ][pass];
                    let actual = [value.rgb, value.world_position, value.normal, value.view][pass];
                    for lane in 0..3 {
                        comparisons += 1;
                        let error = (actual[lane] - expected[lane]).abs();
                        let fraction = error / allowed_error(pass, expected[lane]);
                        pass_fractions[pass] = pass_fractions[pass].max(fraction);
                        pass_absolute_errors[pass] = pass_absolute_errors[pass].max(error);
                        if fraction > maximum {
                            maximum = fraction;
                            worst = json!({"fixture":p.fixture.name,"pixel":sample.pixel,"pass":pass,"lane":lane,"model":model,"absolute_error":error,"criterion_fraction":fraction});
                        }
                    }
                }
            }
        }
    }
    json!({"method":"84 models:12endpointcoord +/-1/256px,64simultaneous screen-corners,8clipW-corners +/-8*2^-24relative; f64 host interpolation plus acceptedBRDF; NOT exhaustive hardware bounds","requires_sub_pixel_precision_bits_at_least":8,"comparisons":comparisons,"max_criterion_fraction":maximum,"per_pass_max_absolute":pass_absolute_errors,"per_pass_max_criterion_fraction":pass_fractions,"worst":worst})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu011_cpu_fixture_oracle_and_snapshot() {
        let fixtures = super::super::fixtures::fixtures();
        let prepared = prepare(&fixtures).expect("valid synthetic fixtures");
        assert_eq!(prepared.len(), 6);
        assert_eq!(
            prepared
                .iter()
                .map(|p| p.budgets.raw_readback_bytes)
                .sum::<usize>(),
            737280
        );
        for p in &prepared {
            assert!(!p.samples.is_empty() && p.samples.len() <= MAX_SAMPLES);
            assert!(!p.clear_pixels.is_empty());
            assert_eq!(p.fixture.uniform_bytes().len(), 160);
            assert_eq!(p.fixture.vertex_bytes().len(), p.budgets.vertex_bytes);
            assert_eq!(p.fixture.index_bytes().len(), p.budgets.index_bytes);
        }
        assert!(
            prepared[5]
                .samples
                .iter()
                .any(|s| s.rgb.into_iter().any(|v| v > 1.0))
        );
        let snapshot = snapshot(&prepared);
        let sensitivity = &snapshot["sensitivity"];
        assert!(
            sensitivity["max_criterion_fraction"].as_f64().unwrap() < 0.8,
            "pre-GPU perturbation envelope lacks margin: {sensitivity}"
        );
        if let Some(path) = std::env::var_os("GPU011_FREEZE_PATH") {
            let path = std::path::PathBuf::from(path);
            assert!(path.starts_with(r"D:\UnturnedRust\agents\agent-3\outputs"));
            std::fs::write(path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
        }
        println!(
            "GPU011_CPU_SUMMARY={}",
            json!({"fixtures":prepared.len(),"samples":prepared.iter().map(|p|p.samples.len()).collect::<Vec<_>>(),"clear":prepared.iter().map(|p|p.clear_pixels.len()).collect::<Vec<_>>(),"sensitivity":sensitivity,"matrix_bits":prepared.iter().map(|p|p.fixture.view_projection.map(f32::to_bits)).collect::<Vec<_>>()})
        );
    }

    #[test]
    fn gpu011_cpu_rejects_adversarial_inputs_before_vulkan() {
        let source = super::super::fixtures::fixtures().remove(0);
        let reject = |f: Fixture| assert!(prepare(&[f]).is_err());
        let mut f = source.clone();
        f.vertices[0].position[0] = f32::NAN;
        reject(f);
        let mut f = source.clone();
        f.vertices[0].normal[0] = f32::INFINITY;
        reject(f);
        let mut f = source.clone();
        f.eye[0] = f32::INFINITY;
        reject(f);
        let mut f = source.clone();
        f.light_rgb[0] = f32::NAN;
        reject(f);
        let mut f = source.clone();
        f.smoothness = f32::INFINITY;
        reject(f);
        let mut f = source.clone();
        f.view_projection[0] = f32::NAN;
        reject(f);
        let mut f = source.clone();
        f.width = 0;
        reject(f);
        let mut f = source.clone();
        f.width = 257;
        reject(f);
        let mut f = source.clone();
        f.height = 257;
        reject(f);
        let mut f = source.clone();
        f.indices[0] = u32::MAX;
        reject(f);
        let mut f = source.clone();
        f.indices.push(0);
        reject(f);
        let mut f = source.clone();
        f.indices = vec![0; 257 * 3];
        reject(f);
        let mut f = source.clone();
        f.vertices = vec![f.vertices[0]; 257];
        reject(f);
        let mut f = source.clone();
        f.vertices[1].position = f.vertices[0].position;
        reject(f);
        let mut f = source.clone();
        f.vertices[0].position[0] = 100.0;
        reject(f);
        let mut f = source.clone();
        f.vertices[0].normal = [0.0; 3];
        reject(f);
        let mut f = source.clone();
        f.vertices[1].normal = [0.0, 0.0, -1.0];
        reject(f);
        let mut f = source.clone();
        f.vertices[0].position = f.eye;
        reject(f);
        let mut f = source.clone();
        f.light_direction = [0.0; 3];
        reject(f);
        let mut f = source.clone();
        f.specular[0] = -0.1;
        reject(f);
        let mut f = source.clone();
        f.width = 240;
        f.height = 200;
        assert!(
            prepare(&[f.clone(), f])
                .unwrap_err()
                .contains("aggregate four-pass"),
            "aggregate four-pass budget"
        );
        assert!(prepare(&[]).is_err());
        assert!(prepare(&vec![source; 17]).is_err());
        assert!(checked_raw_bytes(usize::MAX, 2, 4).is_err());
        assert!(checked_raw_bytes(1, usize::MAX, 4).is_err());
        assert!(checked_geometry_bytes(usize::MAX, 3).is_err());
        assert!(checked_geometry_bytes(3, usize::MAX).is_err());
    }

    #[test]
    fn gpu011_cpu_detects_wrong_spaces_and_interpolation() {
        let prepared = prepare(&super::super::fixtures::fixtures()).unwrap();
        let p = &prepared[1];
        let mut affine_error = 0.0f64;
        let mut premature_normal_error = 0.0f64;
        let mut wrong_y_error = 0.0f64;
        for s in &p.samples {
            let i = s.triangle * 3;
            let v = [
                p.fixture.vertices[p.fixture.indices[i] as usize],
                p.fixture.vertices[p.fixture.indices[i + 1] as usize],
                p.fixture.vertices[p.fixture.indices[i + 2] as usize],
            ];
            let affine = interpolate(v.map(|v| f64v(v.position)), s.lambda);
            let q: [f64; 3] = std::array::from_fn(|i| s.lambda[i] / s.clip_w[i]);
            let weights = q.map(|v| v / q.iter().sum::<f64>());
            let premature = unit(interpolate(
                v.map(|v| unit(f64v(v.normal)).unwrap()),
                weights,
            ))
            .unwrap();
            let clips = v.map(|v| clip(p.fixture.view_projection, v.position));
            let screens = clips.map(|c| {
                let mut screen = screen_from_clip(c, p.fixture.width, p.fixture.height);
                screen[1] = f64::from(p.fixture.height) - screen[1];
                screen
            });
            let wrong_y = evaluate_sample(
                &p.fixture,
                s.pixel,
                s.triangle,
                v,
                screens,
                clips.map(|c| c[3]),
            )
            .unwrap();
            for lane in 0..3 {
                affine_error = affine_error.max(
                    (affine[lane] - s.world_position[lane]).abs()
                        / allowed_error(1, s.world_position[lane]),
                );
                premature_normal_error = premature_normal_error.max(
                    (premature[lane] - s.normal[lane]).abs() / allowed_error(2, s.normal[lane]),
                );
                wrong_y_error = wrong_y_error.max(
                    (wrong_y.world_position[lane] - s.world_position[lane]).abs()
                        / allowed_error(1, s.world_position[lane]),
                );
            }
        }
        assert!(affine_error > 10.0, "affine mutant lacks sensitivity");
        assert!(
            premature_normal_error > 10.0,
            "normalization mutant lacks sensitivity"
        );
        assert!(wrong_y_error > 10.0, "Y flip mutant lacks sensitivity");
        // Same world point/material/light, only eye/roughness change: specular0
        // still has view/roughness-dependent Disney diffuse, not Lambert.
        let f = &prepared[2].fixture;
        let input = Input {
            normal: [0.0, 0.0, 1.0],
            light_direction: unit(f64v(f.light_direction)).unwrap(),
            view_direction: unit(sub(f64v(f.eye), [0.3, 0.2, 0.0])).unwrap(),
            albedo: f64v(f.albedo),
            specular: [0.0; 3],
            smoothness: 0.0,
            light_rgb: f64v(f.light_rgb),
            indirect_diffuse: f64v(f.indirect_diffuse),
        };
        let first = brdf_reference::evaluate(input).unwrap().rgb;
        let other_eye = brdf_reference::evaluate(Input {
            view_direction: unit(sub(f64v(prepared[3].fixture.eye), [0.3, 0.2, 0.0])).unwrap(),
            ..input
        })
        .unwrap()
        .rgb;
        let other_roughness = brdf_reference::evaluate(Input {
            smoothness: 0.75,
            ..input
        })
        .unwrap()
        .rgb;
        assert_ne!(first, other_eye);
        assert_ne!(first, other_roughness);
        let lambert: V3 = std::array::from_fn(|i| {
            input.albedo[i]
                * (input.indirect_diffuse[i]
                    + input.light_rgb[i] * dot(input.normal, input.light_direction).max(0.0))
        });
        let lambert_fraction = (0..3)
            .map(|i| (first[i] - lambert[i]).abs() / allowed_error(0, first[i]))
            .fold(0.0, f64::max);
        let eye_fraction = (0..3)
            .map(|i| (first[i] - other_eye[i]).abs() / allowed_error(0, first[i]))
            .fold(0.0, f64::max);
        let roughness_fraction = (0..3)
            .map(|i| (first[i] - other_roughness[i]).abs() / allowed_error(0, first[i]))
            .fold(0.0, f64::max);
        assert!(lambert_fraction > 10.0, "Lambert mutant lacks margin");
        assert!(eye_fraction > 2.0, "eye dependence lacks margin");
        assert!(
            roughness_fraction > 10.0,
            "roughness dependence lacks margin"
        );
        println!(
            "GPU011_MUTANTS={}",
            json!({"affine_error_fraction":affine_error,"premature_normal_error_fraction":premature_normal_error,"wrongY_error_fraction":wrong_y_error,"specular0_rgb":first,"changed_eye_rgb":other_eye,"changed_smoothness_rgb":other_roughness,"lambert_mutant_fraction":lambert_fraction,"eye_change_fraction":eye_fraction,"roughness_change_fraction":roughness_fraction})
        );
    }
}
