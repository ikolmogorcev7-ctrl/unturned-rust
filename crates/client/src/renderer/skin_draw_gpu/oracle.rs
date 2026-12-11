//! Independent draw math after the accepted GPU-012 scalar skin oracle.
//! No GPU/engine actual supplies ideal geometry or the raster expected values.
use super::super::skin_probe_gpu::{self, DrawSkinExpected};
use super::{codec, fixtures::Scene};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const U: f64 = 1.0 / 16777216.0;
const BAND: f64 = 2.0;
const SUBPIXEL: f64 = 1.0 / 256.0;
const CLEAR: [f32; 4] = [-17., -19., -23., -29.];
fn gamma(n: f64) -> f64 {
    n * U / (1. - n * U)
}
pub(super) fn allowed_error(pass: usize, expected: f64) -> f64 {
    if pass == 0 {
        1e-3 + 1e-4 * expected.abs()
    } else {
        5e-4 + 2e-3 * expected.abs()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Sample {
    pub pixel: [usize; 2],
    pub triangle: usize,
    pub lambda: [f64; 3],
    pub q: [f64; 3],
    pub world: [f64; 3],
    pub uv_depth: [f64; 3],
    pub color: [f64; 3],
}
#[derive(Clone, Debug)]
pub(super) struct PreparedPose {
    pub skin: Vec<DrawSkinExpected>,
    pub world: Vec<[f64; 3]>,
    pub clip: Vec<[f64; 4]>,
    pub screens: Vec<[f64; 2]>,
    pub samples: Vec<Sample>,
    pub clear_pixels: Vec<[usize; 2]>,
    pub conditioning: Value,
}
#[derive(Clone, Debug)]
pub(super) struct PreparedScene {
    pub scene: Scene,
    pub draw: codec::DrawScene,
    pub poses: [PreparedPose; 2],
}

fn transform(matrix: [f32; 16], p: [f64; 3], w: f64) -> [f64; 4] {
    std::array::from_fn(|r| {
        ((f64::from(matrix[r]) * p[0] + f64::from(matrix[4 + r]) * p[1])
            + f64::from(matrix[8 + r]) * p[2])
            + f64::from(matrix[12 + r]) * w
    })
}
fn screen(c: [f64; 4]) -> [f64; 2] {
    [(c[0] / c[3] + 1.) * 32., (1. - c[1] / c[3]) * 32.]
}
fn delta(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn length(v: [f64; 2]) -> f64 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}
fn determinant(s: [[f64; 2]; 3]) -> f64 {
    cross(delta(s[1], s[0]), delta(s[2], s[0]))
}
fn bary(s: [[f64; 2]; 3], p: [f64; 2]) -> Result<[f64; 3], String> {
    let d = determinant(s);
    if !d.is_finite() || d.abs() < 1e-9 {
        return Err("degenerate draw triangle".into());
    }
    let b = cross(delta(p, s[0]), delta(s[2], s[0])) / d;
    let c = cross(delta(s[1], s[0]), delta(p, s[0])) / d;
    Ok([1. - b - c, b, c])
}
fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let v = delta(b, a);
    let q = delta(p, a);
    let t = ((v[0] * q[0] + v[1] * q[1]) / (v[0] * v[0] + v[1] * v[1])).clamp(0., 1.);
    length([q[0] - t * v[0], q[1] - t * v[1]])
}
fn interpolation<const N: usize>(values: [[f64; N]; 3], weights: [f64; 3]) -> [f64; N] {
    std::array::from_fn(|c| {
        weights[0] * values[0][c] + weights[1] * values[1][c] + weights[2] * values[2][c]
    })
}
#[derive(Clone, Copy)]
struct ProjectedTriangle {
    screens: [[f64; 2]; 3],
    w: [f64; 3],
}
fn at(
    pixel: [usize; 2],
    triangle: usize,
    projected: ProjectedTriangle,
    world: [[f64; 3]; 3],
    uv: [[f32; 2]; 3],
    color: [[f32; 3]; 3],
    ndcz: [f64; 3],
) -> Result<Sample, String> {
    let ProjectedTriangle { screens, w } = projected;
    let lambda = bary(screens, [pixel[0] as f64 + 0.5, pixel[1] as f64 + 0.5])?;
    let inv: [f64; 3] = std::array::from_fn(|i| lambda[i] / w[i]);
    let denominator = inv.iter().sum::<f64>();
    if !denominator.is_finite() || denominator < 1. / 16. {
        return Err("perspective denominator below1/16".into());
    }
    let q = inv.map(|x| x / denominator);
    let uv = interpolation(uv.map(|v| v.map(f64::from)), q);
    Ok(Sample {
        pixel,
        triangle,
        lambda,
        q,
        world: interpolation(world, q),
        uv_depth: [
            uv[0],
            uv[1],
            lambda[0] * ndcz[0] + lambda[1] * ndcz[1] + lambda[2] * ndcz[2],
        ],
        color: interpolation(color.map(|v| v.map(f64::from)), q),
    })
}

#[derive(Clone, Debug)]
struct Radius {
    world: [f64; 3],
    clip: [f64; 4],
    screen: [f64; 2],
    ndcz: f64,
}
fn radii(scene: &Scene, skin: DrawSkinExpected, world: [f64; 3], clip: [f64; 4]) -> Radius {
    let world_radius = std::array::from_fn(|r| {
        let propagated = (0..3)
            .map(|c| f64::from(scene.renderer_world[c * 4 + r]).abs() * skin.2[c])
            .sum::<f64>();
        let scale = (0..3)
            .map(|c| {
                f64::from(scene.renderer_world[c * 4 + r]).abs() * (skin.0[c].abs() + skin.2[c])
            })
            .sum::<f64>()
            + f64::from(scene.renderer_world[12 + r]).abs();
        propagated + gamma(8.) * scale
    });
    let clip_radius = std::array::from_fn(|r| {
        let propagated = (0..3)
            .map(|c| f64::from(scene.view_projection[c * 4 + r]).abs() * world_radius[c])
            .sum::<f64>();
        let scale = (0..3)
            .map(|c| {
                f64::from(scene.view_projection[c * 4 + r]).abs()
                    * (world[c].abs() + world_radius[c])
            })
            .sum::<f64>()
            + f64::from(scene.view_projection[12 + r]).abs();
        propagated + gamma(8.) * scale
    });
    let screen_radius = std::array::from_fn(|c| {
        32. * (clip_radius[c] + (clip[c] / clip[3]).abs() * clip_radius[3])
            / (clip[3] - clip_radius[3])
            + gamma(8.) * (64. + 32. * (clip[c] / clip[3]).abs())
            + SUBPIXEL
    });
    let ratio_z =
        (clip_radius[2] + (clip[2] / clip[3]).abs() * clip_radius[3]) / (clip[3] - clip_radius[3]);
    let ndcz = ratio_z + gamma(2.) * ((clip[2] / clip[3]).abs() + ratio_z);
    Radius {
        world: world_radius,
        clip: clip_radius,
        screen: screen_radius,
        ndcz,
    }
}
fn screen_corner(s: [[f64; 2]; 3], radius: &[Radius; 3], corner: usize) -> [[f64; 2]; 3] {
    std::array::from_fn(|i| {
        std::array::from_fn(|c| {
            s[i][c]
                + if corner & (1 << (i * 2 + c)) == 0 {
                    -radius[i].screen[c]
                } else {
                    radius[i].screen[c]
                }
        })
    })
}

/// Executable domain audit for the declared ordinary-f32 and fused schedules.
/// These values are not expected pixels. The f64 oracle above stays independent.
#[derive(Default)]
struct F32Domain {
    checks: usize,
    minimum_nonzero: Option<f32>,
    maximum: f32,
}
impl F32Domain {
    fn check(&mut self, value: f32) -> Result<f32, String> {
        if !value.is_finite() || (value != 0. && !value.is_normal()) {
            return Err("draw f32 schedule is nonfinite/subnormal".into());
        }
        self.checks += 1;
        self.maximum = self.maximum.max(value.abs());
        if value != 0. {
            self.minimum_nonzero = Some(self.minimum_nonzero.unwrap_or(f32::MAX).min(value.abs()));
        }
        Ok(value)
    }
    fn add(&mut self, a: f32, b: f32) -> Result<f32, String> {
        self.rounded(a + b, f64::from(a) + f64::from(b))
    }
    fn mul(&mut self, a: f32, b: f32) -> Result<f32, String> {
        self.rounded(a * b, f64::from(a) * f64::from(b))
    }
    fn div(&mut self, a: f32, b: f32) -> Result<f32, String> {
        self.rounded(a / b, f64::from(a) / f64::from(b))
    }
    fn rounded(&mut self, value: f32, exact: f64) -> Result<f32, String> {
        if exact != 0. && value == 0. {
            return Err("draw f32 nonzero underflowed to zero".into());
        }
        self.check(value)
    }
    fn fma(&mut self, a: f32, b: f32, c: f32) -> Result<f32, String> {
        self.rounded(a.mul_add(b, c), f64::from(a) * f64::from(b) + f64::from(c))
    }
    fn dot(&mut self, a: [f32; 4], b: [f32; 4]) -> Result<f32, String> {
        let mut products = [0.; 4];
        for i in 0..4 {
            self.check(a[i])?;
            self.check(b[i])?;
            products[i] = self.mul(a[i], b[i])?;
        }
        // All contiguous association trees and either possible product FMA.
        // This is a domain test, not permission to change source arithmetic.
        fn sums(d: &mut F32Domain, a: &[f32], b: &[f32], p: &[f32]) -> Result<Vec<f32>, String> {
            if p.len() == 1 {
                return Ok(vec![p[0]]);
            }
            let mut values = Vec::new();
            for split in 1..p.len() {
                let left = sums(d, &a[..split], &b[..split], &p[..split])?;
                let right = sums(d, &a[split..], &b[split..], &p[split..])?;
                for &l in &left {
                    for &r in &right {
                        values.push(d.add(l, r)?);
                        if split == 1 {
                            values.push(d.fma(a[0], b[0], r)?);
                        }
                        if split == p.len() - 1 {
                            values.push(d.fma(a[split], b[split], l)?);
                        }
                    }
                }
            }
            values.sort_by_key(|v| v.to_bits());
            values.dedup_by_key(|v| v.to_bits());
            Ok(values)
        }
        sums(self, &a, &b, &products)?;
        let control = a
            .iter()
            .zip(b)
            .map(|(&a, b)| f64::from(a) * f64::from(b))
            .sum::<f64>();
        self.rounded(control as f32, control)?;
        let s0 = self.add(products[0], products[1])?;
        let s1 = self.add(s0, products[2])?;
        self.add(s1, products[3])
    }
    fn matrix(&mut self, m: [f32; 16], p: [f32; 3]) -> Result<[f32; 4], String> {
        let mut out = [0.; 4];
        for (r, value) in out.iter_mut().enumerate() {
            *value = self.dot(
                [m[r], m[4 + r], m[8 + r], m[12 + r]],
                [p[0], p[1], p[2], 1.],
            )?;
        }
        Ok(out)
    }
    fn dot3(&mut self, a: [f32; 3], b: [f32; 3]) -> Result<f32, String> {
        let p = [
            self.mul(a[0], b[0])?,
            self.mul(a[1], b[1])?,
            self.mul(a[2], b[2])?,
        ];
        let left = self.add(p[0], p[1])?;
        let right = self.add(p[1], p[2])?;
        self.add(p[0], right)?;
        self.fma(a[0], b[0], right)?;
        self.fma(a[1], b[1], p[0])?;
        self.fma(a[2], b[2], left)?;
        let control = f64::from(a[0]) * f64::from(b[0])
            + f64::from(a[1]) * f64::from(b[1])
            + f64::from(a[2]) * f64::from(b[2]);
        self.rounded(control as f32, control)?;
        self.add(left, p[2])
    }
    fn raster(
        &mut self,
        projected: ProjectedTriangle,
        pixel: [usize; 2],
        world: [[f64; 3]; 3],
        uv: [[f32; 2]; 3],
        color: [[f32; 3]; 3],
        ndcz: [f64; 3],
    ) -> Result<(), String> {
        let ProjectedTriangle { screens: points, w } = projected;
        let p = [pixel[0] as f32 + 0.5, pixel[1] as f32 + 0.5];
        let s = points.map(|v| v.map(|x| x as f32));
        let d = [self.add(s[1][0], -s[0][0])?, self.add(s[1][1], -s[0][1])?];
        let e = [self.add(s[2][0], -s[0][0])?, self.add(s[2][1], -s[0][1])?];
        let t = [self.add(p[0], -s[0][0])?, self.add(p[1], -s[0][1])?];
        fn cross32(d: &mut F32Domain, a: [f32; 2], b: [f32; 2]) -> Result<f32, String> {
            let x = d.mul(a[0], b[1])?;
            let y = d.mul(a[1], b[0])?;
            d.fma(a[0], b[1], -y)?;
            d.fma(-a[1], b[0], x)?;
            d.add(x, -y)
        }
        let area = cross32(self, d, e)?;
        let b_n = cross32(self, t, e)?;
        let c_n = cross32(self, d, t)?;
        let b = self.div(b_n, area)?;
        let c = self.div(c_n, area)?;
        let one_b = self.add(1., -b)?;
        let a = self.add(one_b, -c)?;
        let lambda = [a, b, c];
        let mut inv = [0.; 3];
        if lambda.into_iter().any(|v| v < 2.0f32.powi(-16)) {
            return Err("f32 barycentric lattice margin".into());
        }
        for i in 0..3 {
            inv[i] = self.div(lambda[i], w[i] as f32)?;
        }
        let sum01 = self.add(inv[0], inv[1])?;
        let sum = self.add(sum01, inv[2])?;
        if sum < 1. / 16. {
            return Err("f32 perspective denominator".into());
        }
        let mut q = [0.; 3];
        for i in 0..3 {
            q[i] = self.div(inv[i], sum)?;
        }
        if q.into_iter().any(|v| v < 2.0f32.powi(-16)) {
            return Err("f32 perspective weight lattice margin".into());
        }
        for component in 0..3 {
            self.dot3(
                q,
                [
                    world[0][component] as f32,
                    world[1][component] as f32,
                    world[2][component] as f32,
                ],
            )?;
            self.dot3(
                q,
                [
                    color[0][component],
                    color[1][component],
                    color[2][component],
                ],
            )?;
            self.dot3(lambda, ndcz.map(|v| v as f32))?;
            if component < 2 {
                self.dot3(q, [uv[0][component], uv[1][component], uv[2][component]])?;
            }
        }
        Ok(())
    }
    fn receipt(&self) -> Value {
        json!({"checked_operations":self.checks,"minimum_observed_nonzero":self.minimum_nonzero,"minimum_nonzero_f32_bits":self.minimum_nonzero.map(|v|format!("{:08x}",v.to_bits())),"maximum_observed_magnitude":self.maximum,"maximum_f32_bits":format!("{:08x}",self.maximum.to_bits()),
        "schedules":"ordinary f32 all contiguous matrix/dot association trees, possible product FMA, exact-dot rounded control; f32 barycentric/reciprocal/interpolation at all model corners",
        "domain_proof":"catalog referenced skin abs interval[2^-8,4] gives f32 lattice2^-31; dyadic renderer coefficients lattice2^-3 give world2^-34; quantized VP lattice2^-23 gives clip2^-57; screen[4,60] gives screen-f32 lattice2^-21/cross2^-42; positive interior lambda/q>=2^-16 gives weight-f32 lattice2^-39; final products/sums lattice>=2^-73. Conservative2^-120 reserve remains above2^-126. See NUMERICAL_REFERENCE proof and executable schedule checks.",
        "lattice_floor_exponent":-120,"normal_floor_exponent":-126})
    }
}
fn prepare_pose(scene: &Scene, pose: usize) -> Result<PreparedPose, String> {
    let mut skin = Vec::new();
    let mut world = Vec::new();
    let mut clips = Vec::new();
    let mut screens = Vec::new();
    let mut uncertainty = Vec::new();
    for (i, &position) in scene.positions.iter().enumerate() {
        let e = skin_probe_gpu::draw_evaluate(
            &scene.poses[pose].palette,
            position,
            scene.influence_indices[i].map(u32::from),
            scene.weights[i],
        )?;
        let w = transform(scene.renderer_world, e.0, 1.);
        let wp = [w[0], w[1], w[2]];
        let clip = transform(scene.view_projection, wp, 1.);
        skin.push(e);
        world.push(wp);
        clips.push(clip);
        screens.push(screen(clip));
        uncertainty.push(radii(scene, e, wp, clip));
    }
    let mut samples = Vec::new();
    let mut clear_pixels = Vec::new();
    let mut corner_min_area = f64::INFINITY;
    let mut altitude_min = f64::INFINITY;
    let mut mask_radius = 0.0f64;
    let mut f32_domain = F32Domain::default();
    let mut minimum_lambda = f64::INFINITY;
    let mut minimum_q = f64::INFINITY;
    let mut minimum_denominator = f64::INFINITY;
    let mut maximum_w_with_uncertainty = 0.0f64;
    let mut triangles = Vec::new();
    for tri in scene.indices.as_chunks::<3>().0 {
        let ids = tri.map(|v| v as usize);
        let sc = ids.map(|i| screens[i]);
        let radius = ids.map(|i| uncertainty[i].clone());
        let rho = radius.iter().map(|r| length(r.screen)).fold(0., f64::max);
        mask_radius = mask_radius.max(rho);
        let longest = (0..3)
            .map(|i| length(delta(sc[i], sc[(i + 1) % 3])) + 2. * rho)
            .fold(0., f64::max);
        let orientation = determinant(sc).signum();
        for id in ids {
            let c = clips[id];
            let r = &uncertainty[id];
            let ndcz = c[2] / c[3];
            if world[id]
                .iter()
                .zip(r.world)
                .any(|(v, r)| v.abs() + r > 16.)
                || c[3] - r.clip[3] < 1.
                || c[3] + r.clip[3] > 8.
                || ndcz - r.ndcz < 0.05
                || ndcz + r.ndcz > 0.95
            {
                return Err(format!("draw world/clip domain {} pose{pose}", scene.name));
            }
            maximum_w_with_uncertainty = maximum_w_with_uncertainty.max(c[3] + r.clip[3]);
            if skin[id]
                .0
                .iter()
                .zip(skin[id].2)
                .any(|(v, t)| v.abs() - t < 2.0f64.powi(-8) || v.abs() + t > 4.)
            {
                return Err("draw catalog lattice skin interval outside[2^-8,4]".into());
            }
            for corner in 0..8 {
                let p = std::array::from_fn(|a| {
                    (skin[id].0[a]
                        + if corner & (1 << a) == 0 {
                            -skin[id].2[a]
                        } else {
                            skin[id].2[a]
                        }) as f32
                });
                let w = f32_domain.matrix(scene.renderer_world, p)?;
                let c = f32_domain.matrix(scene.view_projection, [w[0], w[1], w[2]])?;
                for a in 0..3 {
                    f32_domain.div(c[a], c[3])?;
                }
            }
            if screens[id]
                .iter()
                .zip(r.screen)
                .any(|(&v, r)| v - r < 4. || v + r > 60.)
            {
                return Err(format!(
                    "draw screen domain {} pose{pose} vertex{id}",
                    scene.name
                ));
            }
        }
        for corner in 0..64 {
            let area = orientation * determinant(screen_corner(sc, &radius, corner)) * 0.5;
            let altitude = 2. * area / longest;
            corner_min_area = corner_min_area.min(area);
            altitude_min = altitude_min.min(altitude);
            if area < 100. || altitude < 12. {
                return Err(format!(
                    "draw geometric conditioning {} pose{pose}: area{area} altitude{altitude}",
                    scene.name
                ));
            }
        }
        triangles.push((ids, sc, radius, rho, longest));
    }
    // Current synthetic catalog intentionally uses one large triangle per scene.
    // Reject overlapping interiors rather than add an occlusion oracle.
    if triangles.len() != 1 {
        return Err("positive draw catalog requires one nonoverlapping triangle".into());
    }
    let (ids, sc, _, rho, _) = &triangles[0];
    for y in 0..64 {
        for x in 0..64 {
            let p = [x as f64 + 0.5, y as f64 + 0.5];
            let lambda = bary(*sc, p)?;
            let distance = (0..3)
                .map(|i| segment_distance(p, sc[i], sc[(i + 1) % 3]))
                .fold(f64::INFINITY, f64::min);
            if distance < BAND + rho {
                continue;
            }
            if lambda.iter().all(|v| *v >= 0.) {
                samples.push(at(
                    [x, y],
                    0,
                    ProjectedTriangle {
                        screens: *sc,
                        w: ids.map(|i| clips[i][3]),
                    },
                    ids.map(|i| world[i]),
                    ids.map(|i| scene.uv[i]),
                    ids.map(|i| scene.color[i]),
                    ids.map(|i| clips[i][2] / clips[i][3]),
                )?);
            } else {
                clear_pixels.push([x, y]);
            }
        }
    }
    if samples.len() > 256 {
        let all = samples;
        samples = (0..256).map(|i| all[i * all.len() / 256].clone()).collect();
    }
    if samples.len() < 32 || clear_pixels.is_empty() {
        return Err("too few safe draw samples/clear".into());
    }
    let mut per_pass_max = [0.0f64; 3];
    let mut per_pass_abs = [0.0f64; 3];
    let mut worst = json!(null);
    let mut worst_fraction = 0.0f64;
    let mut comparisons = 0usize;
    for sample in &samples {
        let (ids, sc, radius, _, longest) = &triangles[sample.triangle];
        let ndcz = ids.map(|i| clips[i][2] / clips[i][3]);
        let mut model_abs = [[0.0f64; 3]; 3];
        for corner in 0..512 {
            let points = screen_corner(*sc, radius, corner & 63);
            let w = std::array::from_fn(|i| {
                clips[ids[i]][3]
                    + if corner & (1 << (6 + i)) == 0 {
                        -radius[i].clip[3]
                    } else {
                        radius[i].clip[3]
                    }
            });
            let value = at(
                sample.pixel,
                sample.triangle,
                ProjectedTriangle { screens: points, w },
                ids.map(|i| world[i]),
                ids.map(|i| scene.uv[i]),
                ids.map(|i| scene.color[i]),
                ndcz,
            )?;
            if value
                .lambda
                .iter()
                .chain(&value.q)
                .any(|&v| v < 2.0f64.powi(-8))
            {
                return Err("unstable model sample: lambda/q lacks positive lattice margin".into());
            }
            minimum_lambda =
                minimum_lambda.min(value.lambda.into_iter().fold(f64::INFINITY, f64::min));
            minimum_q = minimum_q.min(value.q.into_iter().fold(f64::INFINITY, f64::min));
            minimum_denominator = minimum_denominator
                .min(value.lambda.iter().zip(w).map(|(&l, w)| l / w).sum::<f64>());
            f32_domain.raster(
                ProjectedTriangle { screens: points, w },
                sample.pixel,
                ids.map(|i| world[i]),
                ids.map(|i| scene.uv[i]),
                ids.map(|i| scene.color[i]),
                ndcz,
            )?;
            for pass in 0..3 {
                let a = [value.world, value.uv_depth, value.color][pass];
                let e = [sample.world, sample.uv_depth, sample.color][pass];
                for c in 0..3 {
                    model_abs[pass][c] = model_abs[pass][c].max((a[c] - e[c]).abs());
                    comparisons += 1;
                }
            }
        }
        // Matrix errors are propagated above. Attribute uncertainty is bounded
        // separately by convex weights; interpolation f32 reserve uses a
        // declared64-operation roundoff model plus screen/area conditioning.
        let condition = 1. + 64. * longest / (2. * corner_min_area);
        if gamma(64.) * condition >= 2.0f64.powi(-10) {
            return Err("draw interpolation reserve exhausts positive lattice margin".into());
        }
        for pass in 0..3 {
            for c in 0..3 {
                let e = [sample.world, sample.uv_depth, sample.color][pass][c];
                let attr_max = if pass == 0 {
                    ids.map(|i| world[i][c].abs() + uncertainty[i].world[c])
                        .into_iter()
                        .fold(0., f64::max)
                } else if pass == 1 && c == 2 {
                    ndcz.into_iter().map(f64::abs).fold(0., f64::max)
                } else if pass == 1 {
                    ids.map(|i| f64::from(scene.uv[i][c]))
                        .into_iter()
                        .fold(0., f64::max)
                } else {
                    ids.map(|i| f64::from(scene.color[i][c]))
                        .into_iter()
                        .fold(0., f64::max)
                };
                let attr_radius = if pass == 0 {
                    radius.iter().map(|r| r.world[c]).fold(0., f64::max)
                } else if pass == 1 && c == 2 {
                    radius.iter().map(|r| r.ndcz).fold(0., f64::max)
                } else {
                    0.
                };
                let bound = model_abs[pass][c]
                    + attr_radius
                    + gamma(64.) * (1. + attr_max) * condition
                    + 1e-10;
                let fraction = bound / allowed_error(pass, e);
                per_pass_max[pass] = per_pass_max[pass].max(fraction);
                per_pass_abs[pass] = per_pass_abs[pass].max(bound);
                if fraction > worst_fraction {
                    worst_fraction = fraction;
                    worst = json!({"pixel":sample.pixel,"pass":pass,"channel":c,"predicted_bound":bound,"fraction":fraction,"corner_component":model_abs[pass][c],"attribute_radius":attr_radius,"condition":condition});
                }
                if fraction > 0.5 {
                    return Err(format!(
                        "pre-GPU draw bound exceeds0.5 {} pose{pose}: {worst}",
                        scene.name
                    ));
                }
            }
        }
    }
    let conditioning = json!({"method":"512screenXY/reciprocalW box corners + propagated GPU012T + gamma8matrix/gamma64interpolation reserve","model_comparisons":comparisons,"minimum_corner_area":corner_min_area,"minimum_altitude_bound":altitude_min,"minimum_perspective_denominator_bound":1./maximum_w_with_uncertainty,"minimum_checked_denominator":minimum_denominator,"minimum_corner_lambda":minimum_lambda,"minimum_corner_q":minimum_q,"f32_domain":f32_domain.receipt(),"mask_vertex_motion_radius":mask_radius,"per_pass_predicted_absolute":per_pass_abs,"per_pass_predicted_gate_fraction":per_pass_max,"worst":worst,"max_fraction":worst_fraction,"subpixel_bits_minimum":8,"mask_stability":"ideal boundary distance>=2+maxEuclideanVertexRadius; each edge Hausdorff displacement<=radius; corner lambdas/q strictly positive","scope":"bounded catalog model, not universal Vulkan interpolation theorem"});
    Ok(PreparedPose {
        skin,
        world,
        clip: clips,
        screens,
        samples,
        clear_pixels,
        conditioning,
    })
}

pub(super) fn prepare(scenes: &[Scene]) -> Result<Vec<PreparedScene>, String> {
    let draw = scenes
        .iter()
        .map(Scene::draw_scene)
        .collect::<Result<Vec<_>, _>>()?;
    codec::validate_plan(&draw)?;
    scenes
        .iter()
        .zip(draw)
        .map(|(scene, draw)| {
            codec::validate_scene(&draw)?;
            if scene
                .renderer_world
                .iter()
                .any(|&v| (f64::from(v) * 8.).fract() != 0.)
                || scene
                    .view_projection
                    .iter()
                    .any(|&v| (f64::from(v) * 8388608.).fract() != 0.)
            {
                return Err("draw private catalog matrix lattice policy".into());
            }
            if scene
                .uv
                .iter()
                .flatten()
                .chain(scene.color.iter().flatten())
                .any(|&v| v != 0. && v.abs() < 2.0f32.powi(-8))
            {
                return Err("draw private catalog static attribute lattice policy".into());
            }
            let poses = [prepare_pose(scene, 0)?, prepare_pose(scene, 1)?];
            Ok(PreparedScene {
                scene: scene.clone(),
                draw,
                poses,
            })
        })
        .collect()
}

fn transposed(m: [f32; 16]) -> [f32; 16] {
    std::array::from_fn(|i| m[(i % 4) * 4 + i / 4])
}

/// Deliberately wrong CPU models. No invalid Vulkan commands are submitted.
fn negative_at(
    p: &PreparedScene,
    pose: usize,
    pixel: [usize; 2],
    kind: &str,
) -> Result<(Option<Sample>, bool), String> {
    let scene = &p.scene;
    let expected = &p.poses[pose];
    let ids = [
        scene.indices[0] as usize,
        scene.indices[1] as usize,
        scene.indices[2] as usize,
    ];
    if kind == "wrong-index-selection" {
        return Ok((None, true));
    } // [i0,i0,i2] has no covered area; winding alone is not used.
    let source = if kind == "stale-A-for-B" {
        &p.poses[0]
    } else {
        expected
    };
    let local = ids.map(|i| {
        if kind == "no-deformation" {
            scene.positions[i].map(f64::from)
        } else {
            source.skin[i].0
        }
    });
    let mut world = [[0.; 3]; 3];
    let mut clips = [[0.; 4]; 3];
    for i in 0..3 {
        let w = if kind == "missing-renderer" {
            local[i]
        } else {
            let m = if kind == "transpose-renderer" {
                transposed(scene.renderer_world)
            } else {
                scene.renderer_world
            };
            let v = transform(m, local[i], if kind == "padding-W0" { 0. } else { 1. });
            [v[0], v[1], v[2]]
        };
        world[i] = if kind == "double-renderer" {
            let v = transform(scene.renderer_world, w, 1.);
            [v[0], v[1], v[2]]
        } else {
            w
        };
        clips[i] = transform(
            scene.view_projection,
            world[i],
            if kind == "padding-W0" { 0. } else { 1. },
        );
    }
    if clips.iter().all(|c| c[3] <= 0.) {
        return Ok((None, true));
    }
    if clips.iter().any(|c| c[3] <= 0.) {
        return Err("negative model crosses eye plane; no clipping oracle".into());
    }
    let mut screens = clips.map(screen);
    if matches!(kind, "missing-Y-flip" | "double-Y-flip") {
        for s in &mut screens {
            s[1] = 64. - s[1];
        }
    }
    let pixel_center = [pixel[0] as f64 + 0.5, pixel[1] as f64 + 0.5];
    let wrong_edge_distance = (0..3)
        .map(|i| segment_distance(pixel_center, screens[i], screens[(i + 1) % 3]))
        .fold(f64::INFINITY, f64::min);
    let certified = wrong_edge_distance > 2.;
    let lambda = bary(screens, pixel_center)?;
    if lambda.iter().any(|&v| v < 0.) {
        return Ok((None, certified));
    }
    let depth = lambda
        .iter()
        .zip(clips)
        .map(|(&l, c)| l * c[2] / c[3])
        .sum::<f64>();
    if !(0.0..=1.).contains(&depth) {
        return Ok((None, certified && (depth < -0.01 || depth > 1.01)));
    }
    let attr_ids = if kind == "wrong-static-attribute-index" {
        [ids[1], ids[2], ids[0]]
    } else {
        ids
    };
    let mut value = at(
        pixel,
        0,
        ProjectedTriangle {
            screens,
            w: clips.map(|c| c[3]),
        },
        world,
        attr_ids.map(|i| scene.uv[i]),
        attr_ids.map(|i| scene.color[i]),
        clips.map(|c| c[2] / c[3]),
    )?;
    if kind == "affine-varyings" {
        value.world = interpolation(world, value.lambda);
        let uv = interpolation(attr_ids.map(|i| scene.uv[i].map(f64::from)), value.lambda);
        value.uv_depth[0] = uv[0];
        value.uv_depth[1] = uv[1];
        value.color = interpolation(
            attr_ids.map(|i| scene.color[i].map(f64::from)),
            value.lambda,
        );
    }
    if kind == "perspective-NDC-depth" {
        value.uv_depth[2] = interpolation(clips.map(|c| [c[2] / c[3]]), value.q)[0];
    }
    if kind == "minus-one-to-one-depth" {
        value.uv_depth[2] = 2. * value.uv_depth[2] - 1.;
    }
    if kind == "HDR-clamp" {
        value.color = value.color.map(|v| v.clamp(0., 1.));
    }
    Ok((Some(value), certified))
}

pub(super) fn negative_controls(prepared: &[PreparedScene]) -> Result<Value, String> {
    let names = [
        "stale-A-for-B",
        "no-deformation",
        "wrong-index-selection",
        "wrong-static-attribute-index",
        "transpose-renderer",
        "missing-renderer",
        "double-renderer",
        "affine-varyings",
        "missing-Y-flip",
        "double-Y-flip",
        "perspective-NDC-depth",
        "minus-one-to-one-depth",
        "HDR-clamp",
        "padding-W0",
    ];
    let mut receipts = Vec::new();
    for name in names {
        let mut worst_fraction = 0.0f64;
        let mut worst = json!(null);
        let mut coverage = json!(null);
        let mut numeric_components = 0usize;
        let mut tested_pixels = 0usize;
        for p in prepared {
            for pose in 0..2 {
                if name == "stale-A-for-B" && pose == 0 {
                    continue;
                }
                let expected = &p.poses[pose];
                for sample in &expected.samples {
                    tested_pixels += 1;
                    let (wrong, coverage_certified) = negative_at(p, pose, sample.pixel, name)?;
                    if let Some(value) = wrong {
                        for pass in 0..3 {
                            for c in 0..3 {
                                let e = [sample.world, sample.uv_depth, sample.color][pass][c];
                                let a = [value.world, value.uv_depth, value.color][pass][c];
                                let absolute = (a - e).abs();
                                let fraction = absolute / allowed_error(pass, e);
                                numeric_components += 1;
                                if fraction > worst_fraction {
                                    worst_fraction = fraction;
                                    worst = json!({"scene":p.scene.name,"pose":pose,"pixel":sample.pixel,"pass":pass,"channel":c,"expected":e,"wrong":a,"absolute":absolute,"gate":allowed_error(pass,e),"gate_fraction":fraction});
                                }
                            }
                        }
                    } else if coverage.is_null() && coverage_certified {
                        coverage = json!({"scene":p.scene.name,"pose":pose,"pixel":sample.pixel,"frozen":"covered alpha1","wrong":"clear alpha-29","wrong_model_coverage_certified":true});
                    }
                }
                // Every frozen clear pixel belongs to the complement of the union.
                // One changed membership is an exact clear/alpha discrimination.
                if coverage.is_null() {
                    for &pixel in &expected.clear_pixels {
                        tested_pixels += 1;
                        let (wrong, coverage_certified) = negative_at(p, pose, pixel, name)?;
                        if wrong.is_some() && coverage_certified {
                            coverage = json!({"scene":p.scene.name,"pose":pose,"pixel":pixel,"frozen":"clear alpha-29","wrong":"covered alpha1","wrong_model_coverage_certified":true});
                            break;
                        }
                    }
                }
            }
        }
        if worst_fraction < 10. && coverage.is_null() {
            return Err(format!(
                "draw CPU negative {name} has no >=10gate/exactcoverage discrimination: {worst}"
            ));
        }
        receipts.push(json!({"name":name,"tested_pixels":tested_pixels,"numeric_components":numeric_components,"worst_numeric":worst,"max_gate_fraction":worst_fraction,"exact_coverage":coverage,"passed":true}));
    }
    Ok(
        json!({"criterion":"designated numeric error>=10 fixed gates OR exact covered/clear alpha mismatch; CPU models only","wrong_coverage_policy":"pixel farther than2px from wrong-model edges; or exact zero-area triangle/all vertices behind eye; depth clipping reserve0.01","index_model":"[i0,i0,i2] degenerate, not a winding permutation; separate static-index rotation","padding_model":"vec4(xyz,wirepad0) through both matrices; all fixture vertices behind eye","Y_models":"missing backend flip or applying it twice both yield y_screen=64-expected_y","controls":receipts}),
    )
}

fn words(bytes: &[u8]) -> Vec<String> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|v| format!("{:08x}", u32::from_le_bytes(*v)))
        .collect()
}
fn bits<const N: usize>(values: [f64; N]) -> [String; N] {
    values.map(|v| format!("{:016x}", v.to_bits()))
}
fn constants() -> Value {
    json!({"world_absolute":1e-3,"world_relative":1e-4,"uv_depth_color_absolute":5e-4,"uv_depth_color_relative":2e-3,"constants_bits":[bits([1e-3,1e-4,5e-4,2e-3])],"clear":CLEAR,"clear_f32_bits":CLEAR.map(|v|format!("{:08x}",v.to_bits())),"band_pixels":BAND,"subpixel_endpoint_radius":SUBPIXEL,"band_subpixel_bits":bits([BAND,SUBPIXEL]),"u_bits":format!("{:016x}",U.to_bits()),"gamma_2_8_64_bits":bits([gamma(2.),gamma(8.),gamma(64.)]),"model_fraction_negative_margin_bits":bits([0.5,10.]),
        "domain":{"renderer_linear_max":4,"renderer_translation_max":8,"VP_max":8,"new_matrix_min_power":-16,"referenced_world_abs_max":16,"W_bounds":[1,8],"NDC_z_bounds_bits":bits([0.05,0.95]),"screen_xy_bounds":[4,60],"triangle_area_min":100,"altitude_min":12,"perspective_denominator_min_bits":bits([1./16.]),"corner_lambda_q_min_power":-8,"f32_lambda_q_min_power":-16,"catalog_skin_abs_min_power":-8,"catalog_skin_abs_max":4,"renderer_lattice_power":-3,"VP_lattice_power":-23,"static_abs_min_power":-8,"lattice_conservative_power":-120,"normal_f32_min_power":-126},
        "dimensions":[64,64],"passes":["worldP","UV+depth","linearRGB"],"compiler":"Naga27.0.3 Options::default, onceYflip, positiveviewport, f32only","expected_skin":"acceptedGPU012draw_evaluate exact finalf32 inputs, no duplicate formula","snapshot_rounding":"1e-12+2e-12abs(frozen) only decimalf64views; bits/uploads/masks/integers/strings exact"})
}

pub(super) fn snapshot(prepared: &[PreparedScene]) -> Value {
    json!({"schema":"gpu013-compute-indexed-draw-independent-v1","task":"GPU-013","constants":constants(),"negative_controls":negative_controls(prepared).expect("prepared negative controls"),"plan":codec::validate_plan(&prepared.iter().map(|p|p.draw.clone()).collect::<Vec<_>>()).expect("prepared plan"),
        "scenes":prepared.iter().map(|p|json!({"name":p.scene.name,"camera":p.scene.camera,"construction":p.scene.construction,
            "uploads":{"header_words":words(&p.draw.frames[0].header),"vertex_words":words(&p.draw.frames[0].vertices),"palette_words":p.draw.frames.iter().map(|f|words(&f.palette)).collect::<Vec<_>>(),"static_words":words(&p.draw.static_attrs),"index_words":words(&p.draw.indices),"uniform_words":words(&p.draw.uniform)},
            "poses":p.poses.iter().enumerate().map(|(i,pose)|json!({"name":p.scene.poses[i].name,
                "skin":pose.skin.iter().map(|s|json!({"xyz":s.0,"s":s.1,"t":s.2,"xyz_bits":bits(s.0),"s_bits":bits(s.1),"t_bits":bits(s.2)})).collect::<Vec<_>>(),
                "world":pose.world,"world_bits":pose.world.iter().copied().map(bits).collect::<Vec<_>>(),"clip":pose.clip,"clip_bits":pose.clip.iter().copied().map(bits).collect::<Vec<_>>(),"screens":pose.screens,"screens_bits":pose.screens.iter().copied().map(bits).collect::<Vec<_>>(),"clear_pixels":pose.clear_pixels,"conditioning":pose.conditioning,
                "samples":pose.samples.iter().map(|s|json!({"pixel":s.pixel,"triangle":s.triangle,"lambda":s.lambda,"q":s.q,"world":s.world,"uv_depth":s.uv_depth,"color":s.color,"world_bits":bits(s.world),"uv_depth_bits":bits(s.uv_depth),"color_bits":bits(s.color)})).collect::<Vec<_>>()
            })).collect::<Vec<_>>()
        })).collect::<Vec<_>>()})
}

fn compare(a: &Value, b: &Value, path: &str) -> Result<(), String> {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            if let (Some(a), Some(b)) = (a.as_u64(), b.as_u64()) {
                return if a == b {
                    Ok(())
                } else {
                    Err(format!("draw exact integer {path}"))
                };
            }
            if let (Some(a), Some(b)) = (a.as_i64(), b.as_i64()) {
                return if a == b {
                    Ok(())
                } else {
                    Err(format!("draw exact integer {path}"))
                };
            }
            let a = a.as_f64().ok_or("number")?;
            let b = b.as_f64().ok_or("frozen number")?;
            if (a - b).abs() > 1e-12 + 2e-12 * b.abs() {
                return Err(format!("draw CPU snapshot {path}"));
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                compare(a, b, &format!("{path}[{i}]"))?;
            }
        }
        (Value::Object(a), Value::Object(b)) if a.len() == b.len() => {
            for (k, a) in a {
                compare(a, b.get(k).ok_or("frozen key")?, &format!("{path}.{k}"))?;
            }
        }
        (a, b) if a == b => {}
        _ => return Err(format!("draw CPU snapshot shape {path}")),
    }
    Ok(())
}
fn from_bits<const N: usize>(v: &Value) -> Result<[f64; N], String> {
    let a = v.as_array().ok_or("frozen bits")?;
    if a.len() != N {
        return Err("frozen bits length".into());
    }
    let mut out = [0.; N];
    for (o, v) in out.iter_mut().zip(a) {
        *o = f64::from_bits(
            u64::from_str_radix(v.as_str().ok_or("bit string")?, 16).map_err(|e| e.to_string())?,
        );
        if !o.is_finite() {
            return Err("frozen nonfinite".into());
        }
    }
    Ok(out)
}
pub(super) fn decode_frozen(
    mut prepared: Vec<PreparedScene>,
    frozen: &Value,
) -> Result<Vec<PreparedScene>, String> {
    let live = snapshot(&prepared);
    compare(&live, frozen, "draw")?;
    // compare() permits only the separate tiny f64 parser/platform allowance;
    // exact bit strings above preserve all noninteger gate constants.
    for (i, p) in prepared.iter_mut().enumerate() {
        let f = &frozen["scenes"][i];
        if live["scenes"][i]["uploads"] != f["uploads"] {
            return Err("draw frozen upload words".into());
        }
        for (j, pose) in p.poses.iter_mut().enumerate() {
            let q = &f["poses"][j];
            if live["scenes"][i]["poses"][j]["clear_pixels"] != q["clear_pixels"] {
                return Err("draw frozen clear mask".into());
            }
            for (k, s) in pose.skin.iter_mut().enumerate() {
                let v = &q["skin"][k];
                *s = (
                    from_bits(&v["xyz_bits"])?,
                    from_bits(&v["s_bits"])?,
                    from_bits(&v["t_bits"])?,
                );
            }
            for (index, value) in pose.world.iter_mut().enumerate() {
                *value = from_bits(&q["world_bits"][index])?;
            }
            for (index, value) in pose.clip.iter_mut().enumerate() {
                *value = from_bits(&q["clip_bits"][index])?;
            }
            for (index, value) in pose.screens.iter_mut().enumerate() {
                *value = from_bits(&q["screens_bits"][index])?;
            }
            for (k, s) in pose.samples.iter_mut().enumerate() {
                let v = &q["samples"][k];
                if live["scenes"][i]["poses"][j]["samples"][k]["pixel"] != v["pixel"] {
                    return Err("draw frozen sample mask".into());
                }
                s.world = from_bits(&v["world_bits"])?;
                s.uv_depth = from_bits(&v["uv_depth_bits"])?;
                s.color = from_bits(&v["color_bits"])?;
            }
        }
    }
    Ok(prepared)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gpu013_independent_cpu_snapshot() {
        let scenes = super::super::fixtures::scenes().unwrap();
        let prepared = prepare(&scenes).unwrap();
        let snapshot = snapshot(&prepared);
        // The parent CPU test is the sole writer of GPU013_FREEZE_PATH.
        assert_eq!(snapshot["task"], "GPU-013");
        println!(
            "GPU013_CPU_MODEL={}",
            json!({"scenes":prepared.iter().map(|p|json!({"name":p.scene.name,"poses":p.poses.iter().map(|q|json!({"samples":q.samples.len(),"clear":q.clear_pixels.len(),"conditioning":q.conditioning})).collect::<Vec<_>>()})).collect::<Vec<_>>()})
        );
    }

    #[test]
    fn gpu013_preallocation_geometry_and_channel_negatives() {
        let scenes = super::super::fixtures::scenes().unwrap();
        let original = &scenes[1];
        for channel in 0..4 {
            let mut bad = original.clone();
            match channel {
                0 => {
                    bad.uv.pop();
                }
                1 => bad.uv.push([0., 0.]),
                2 => {
                    bad.color.pop();
                }
                _ => bad.color.push([0.; 3]),
            }
            assert!(bad.draw_scene().unwrap_err().contains("exact counts"));
        }
        let mut bad = original.clone();
        bad.positions[bad.indices[0] as usize][2] = 2.75;
        assert!(prepare(&[bad]).is_err(), "clipping/eye-plane domain");
        let mut bad = original.clone();
        for &id in &bad.indices {
            bad.positions[id as usize] = [0., 0., 1.];
        }
        assert!(prepare(&[bad]).is_err(), "degenerate triangle");
        let mut bad = original.clone();
        for &id in &bad.indices {
            bad.positions[id as usize][0] *= 0.1;
            bad.positions[id as usize][1] *= 0.1;
        }
        assert!(prepare(&[bad]).is_err(), "ill-conditioned area/altitude");
        let mut bad = original.clone();
        bad.indices.extend_from_within(..);
        assert!(prepare(&[bad]).is_err(), "overlapping triangle interiors");
        let mut bad = original.clone();
        bad.view_projection[0] = f32::from_bits(1);
        assert!(prepare(&[bad]).is_err(), "subnormal new input domain");
        let mut bad = original.clone();
        bad.view_projection = [0.; 16];
        assert!(prepare(&[bad]).is_err(), "singular projection");
        let mut domain = F32Domain::default();
        assert!(domain.check(f32::NAN).is_err());
        assert!(domain.check(f32::INFINITY).is_err());
        assert!(domain.mul(f32::MIN_POSITIVE, 0.5).is_err());
        assert!(
            domain.mul(f32::MIN_POSITIVE, f32::MIN_POSITIVE).is_err(),
            "nonzero product underflow-to-zero"
        );
        assert!(
            domain.div(f32::MIN_POSITIVE, f32::MAX).is_err(),
            "nonzero quotient underflow-to-zero"
        );
        assert!(
            domain
                .fma(f32::MIN_POSITIVE, f32::MIN_POSITIVE, 0.)
                .is_err(),
            "nonzero FMA underflow-to-zero"
        );
        assert!(domain.check(0.).is_ok());
        assert!(domain.check(-0.).is_ok());
        // A mask is a frozen CPU inventory. Reclassifying one interior as clear
        // fails before any instance even if a future GPU happens to cover it.
        let prepared = prepare(&scenes).unwrap();
        let mut frozen = snapshot(&prepared);
        frozen["scenes"][0]["poses"][0]["clear_pixels"][0] =
            json!(prepared[0].poses[0].samples[0].pixel);
        assert!(
            decode_frozen(prepared, &frozen).is_err(),
            "unstable/changed CPU mask"
        );
    }
}
