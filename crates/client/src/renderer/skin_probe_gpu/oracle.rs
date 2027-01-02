//! GPU-012 independent scalar f64 oracle over the final transmitted f32 words.
//! No glam transform, engine deformation, WGSL or readback produces expected.

use native_engine::rig::Affine;
use serde::Serialize;
use serde_json::{Value, json};

pub(super) const POSITION_MIN: f32 = 1.0 / 4096.0;
pub(super) const POSITION_MAX: f32 = 64.0;
pub(super) const MATRIX_MAX: f32 = 16.0;
pub(super) const TRANSLATION_MAX: f32 = 64.0;
pub(super) const WEIGHT_MIN: f32 = 1.0 / 65536.0;
pub(super) const WEIGHT_SUM_TOLERANCE: f64 = 1e-4;
pub(super) const U: f64 = 1.0 / 16_777_216.0;
pub(super) const GAMMA64: f64 = (64.0 * U) / (1.0 - 64.0 * U);
pub(super) const ABSOLUTE_FLOOR: f64 = 2e-6;

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Expected {
    pub xyz: [f64; 3],
    pub s: [f64; 3],
    pub t: [f64; 3],
}

impl Expected {
    pub(super) fn frozen(self) -> Value {
        json!({"xyz":self.xyz,"s":self.s,"t":self.t,
            "xyz_bits":self.xyz.map(|v|format!("{:016x}",v.to_bits())),
            "s_bits":self.s.map(|v|format!("{:016x}",v.to_bits())),
            "t_bits":self.t.map(|v|format!("{:016x}",v.to_bits()))})
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub(super) struct ScheduleStats {
    pub min_nonzero_input: Option<f64>,
    pub max_abs_input: f64,
    pub min_nonzero_intermediate: Option<f64>,
    pub max_abs_intermediate: f64,
    pub intermediate_checks: u64,
}

fn extrema(minimum: &mut Option<f64>, maximum: &mut f64, value: f64) {
    let magnitude = value.abs();
    *maximum = maximum.max(magnitude);
    if magnitude != 0.0 {
        *minimum = Some(minimum.map_or(magnitude, |v| v.min(magnitude)));
    }
}

impl ScheduleStats {
    pub(super) fn input(&mut self, value: f32) {
        extrema(
            &mut self.min_nonzero_input,
            &mut self.max_abs_input,
            f64::from(value),
        );
    }
    fn intermediate(&mut self, value: f32) -> Result<f32, String> {
        if !value.is_finite() || (value != 0.0 && !value.is_normal()) {
            return Err("nonfinite or nonzero-subnormal arithmetic intermediate".into());
        }
        self.intermediate_checks += 1;
        extrema(
            &mut self.min_nonzero_intermediate,
            &mut self.max_abs_intermediate,
            f64::from(value),
        );
        Ok(value)
    }
    pub(super) fn merge(&mut self, other: &Self) {
        if let Some(v) = other.min_nonzero_input {
            extrema(&mut self.min_nonzero_input, &mut self.max_abs_input, v);
        }
        self.max_abs_input = self.max_abs_input.max(other.max_abs_input);
        if let Some(v) = other.min_nonzero_intermediate {
            extrema(
                &mut self.min_nonzero_intermediate,
                &mut self.max_abs_intermediate,
                v,
            );
        }
        self.max_abs_intermediate = self.max_abs_intermediate.max(other.max_abs_intermediate);
        self.intermediate_checks += other.intermediate_checks;
    }
}

fn bounded(value: f32, maximum: f32, label: &str) -> Result<(), String> {
    if !value.is_finite() || (value != 0.0 && (value.abs() < POSITION_MIN || value.abs() > maximum))
    {
        return Err(format!("out-of-domain {label}"));
    }
    Ok(())
}

fn matrix_domain(matrix: &[f32; 16]) -> Result<(), String> {
    for (column, values) in matrix.as_chunks::<4>().0.iter().enumerate() {
        for &v in &values[..3] {
            bounded(
                v,
                if column == 3 {
                    TRANSLATION_MAX
                } else {
                    MATRIX_MAX
                },
                "matrix",
            )?;
        }
    }
    if matrix[3] != 0.0 || matrix[7] != 0.0 || matrix[11] != 0.0 || matrix[15] != 1.0 {
        return Err("affine last row must be numerically exact [0,0,0,1]".into());
    }
    Ok(())
}

pub(super) fn validate_palette(palette: &[[f32; 16]]) -> Result<(), String> {
    if !(1..=256).contains(&palette.len()) {
        return Err("palette count".into());
    }
    for &matrix in palette {
        matrix_domain(&matrix)?;
        Affine::from_cols(matrix).map_err(|e| format!("native Affine policy: {e}"))?;
    }
    Ok(())
}

fn validate_vertex(
    palette: &[[f32; 16]],
    position: [f32; 3],
    indices: [u32; 4],
    weights: [f32; 4],
) -> Result<(), String> {
    if !(1..=256).contains(&palette.len()) {
        return Err("palette count".into());
    }
    for value in position {
        bounded(value, POSITION_MAX, "position")?;
    }
    let mut sum = 0.0;
    for (&index, &weight) in indices.iter().zip(&weights) {
        if index > 65535 {
            return Err("raw index exceeds u16".into());
        }
        if !weight.is_finite()
            || !(0.0..=1.0).contains(&weight)
            || (weight > 0.0 && weight < WEIGHT_MIN)
        {
            return Err("out-of-domain weight".into());
        }
        if weight > 0.0 {
            let matrix = palette
                .get(index as usize)
                .ok_or("positive-weight palette index")?;
            matrix_domain(matrix)?;
        }
        sum += f64::from(weight);
    }
    if (sum - 1.0).abs() > WEIGHT_SUM_TOLERANCE {
        return Err("weight sum".into());
    }
    Ok(())
}

fn unique(values: &mut Vec<f32>, value: f32) {
    if !values.iter().any(|v| v.to_bits() == value.to_bits()) {
        values.push(value);
    }
}

// Every ordered binary parenthesization of four products, including fusion of
// either leaf product into its parent add. This strictly includes the shader's
// declared left-associated schedule; extra parenthesizations are preflight only.
fn sum_products(terms: &[(f32, f32)], stats: &mut ScheduleStats) -> Result<Vec<f32>, String> {
    if terms.len() == 1 {
        return Ok(vec![stats.intermediate(terms[0].0 * terms[0].1)?]);
    }
    let mut values = Vec::new();
    for split in 1..terms.len() {
        let left = sum_products(&terms[..split], stats)?;
        let right = sum_products(&terms[split..], stats)?;
        for &a in &left {
            for &b in &right {
                unique(&mut values, stats.intermediate(a + b)?);
                if split == 1 {
                    unique(
                        &mut values,
                        stats.intermediate(terms[0].0.mul_add(terms[0].1, b))?,
                    );
                }
                if split + 1 == terms.len() {
                    let last = terms[split];
                    unique(&mut values, stats.intermediate(last.0.mul_add(last.1, a))?);
                }
            }
        }
    }
    Ok(values)
}

pub(super) fn preflight(
    palette: &[[f32; 16]],
    position: [f32; 3],
    indices: [u32; 4],
    weights: [f32; 4],
) -> Result<ScheduleStats, String> {
    validate_vertex(palette, position, indices, weights)?;
    let mut stats = ScheduleStats::default();
    for v in position.into_iter().chain(weights) {
        stats.input(v);
    }
    for coordinate in 0..3 {
        let mut accumulated = vec![0.0f32];
        for (&index, &weight) in indices.iter().zip(&weights) {
            // This branch precedes indexing, including sentinel65535 and -0.
            if weight == 0.0 {
                continue;
            }
            let matrix = &palette[index as usize];
            for &v in matrix {
                stats.input(v);
            }
            let terms = [
                (matrix[coordinate], position[0]),
                (matrix[4 + coordinate], position[1]),
                (matrix[8 + coordinate], position[2]),
                (matrix[12 + coordinate], 1.0),
            ];
            let transformed = sum_products(&terms, &mut stats)?;
            let mut next = Vec::new();
            for &point in &transformed {
                let weighted = stats.intermediate(point * weight)?;
                for &previous in &accumulated {
                    unique(&mut next, stats.intermediate(previous + weighted)?);
                    unique(
                        &mut next,
                        stats.intermediate(point.mul_add(weight, previous))?,
                    );
                }
            }
            accumulated = next;
        }
    }
    Ok(stats)
}

pub(super) fn evaluate(
    palette: &[[f32; 16]],
    position: [f32; 3],
    indices: [u32; 4],
    weights: [f32; 4],
) -> Result<Expected, String> {
    preflight(palette, position, indices, weights)?;
    let mut xyz = [0.0; 3];
    let mut s = [0.0; 3];
    for (&index, &weight) in indices.iter().zip(&weights) {
        if weight == 0.0 {
            continue;
        }
        let m = &palette[index as usize];
        let w = f64::from(weight);
        for c in 0..3 {
            let tx = f64::from(m[c]) * f64::from(position[0]);
            let ty = f64::from(m[4 + c]) * f64::from(position[1]);
            let tz = f64::from(m[8 + c]) * f64::from(position[2]);
            let translation = f64::from(m[12 + c]);
            xyz[c] += w * (((tx + ty) + tz) + translation);
            s[c] += w.abs() * (tx.abs() + ty.abs() + tz.abs() + translation.abs());
        }
    }
    if xyz.into_iter().chain(s).any(|v| !v.is_finite()) {
        return Err("nonfinite f64 reference".into());
    }
    let t = s.map(|value| ABSOLUTE_FLOOR + GAMMA64 * value);
    Ok(Expected { xyz, s, t })
}

pub(super) fn domain() -> Value {
    json!({"position_nonzero_min":POSITION_MIN,"position_max":POSITION_MAX,
        "matrix3x3_nonzero_min":POSITION_MIN,"matrix3x3_max":MATRIX_MAX,
        "translation_nonzero_min":POSITION_MIN,"translation_max":TRANSLATION_MAX,
        "positive_weight_min":WEIGHT_MIN,"weight_max":1,"weight_sum_tolerance":WEIGHT_SUM_TOLERANCE,
        "weight_sum_tolerance_bits":format!("{:016x}",WEIGHT_SUM_TOLERANCE.to_bits()),
        "position_min_f32_bits":format!("{:08x}",POSITION_MIN.to_bits()),
        "positive_weight_min_f32_bits":format!("{:08x}",WEIGHT_MIN.to_bits()),
        "arithmetic":"all relevant f32 intermediates finite normal or exactzero; signedzero valid",
        "lattice":"position/matrix/translation multiples2^-35,weights2^-39,expandedweightedterms2^-109>2^-126",
        "position_padding_bits":"00000000","output_padding_bits":"00000000"})
}

pub(super) fn criterion() -> Value {
    json!({"expression":"T_c=2e-6+gamma64*S_c;gamma64=(64*u)/(1-64*u);u=2^-24",
        "u":U,"gamma64":GAMMA64,"floor":ABSOLUTE_FLOOR,
        "u_bits":format!("{:016x}",U.to_bits()),"gamma64_bits":format!("{:016x}",GAMMA64.to_bits()),
        "floor_bits":format!("{:016x}",ABSOLUTE_FLOOR.to_bits()),
        "s_expression":"sum active abs(w)*(abs(m0*x)+abs(m1*y)+abs(m2*z)+abs(translation)) before cancellation",
        "engine_against_reference":"T","gpu_against_reference":"T","direct_gpu_against_engine":"2T if reported",
        "affine_schedule":"((M[0].xyz*x+M[1].xyz*y)+M[2].xyz*z)+M[3].xyz*1; result=result+transformed*weight lanes0..3",
        "preflight":"all ordered 4term sum trees with leaf-FMA contractions; original influence order with separate/fused weighted accumulation",
        "cpu_snapshot_only":"1e-12+2e-12*abs(frozen); uploaded words/domain/criterion bits/inventory exact; GPU uses frozen xyz_bits/t_bits"})
}

pub(super) fn snapshot(fixtures: &[super::fixtures::Fixture]) -> Result<Value, String> {
    super::fixtures::snapshot(fixtures)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_scalar_anchors_and_domain_preflight() {
        let fixtures = super::super::fixtures::fixtures().unwrap();
        let snapshot = snapshot(&fixtures).unwrap();
        assert_eq!(snapshot["fixture_count"], 10);
        assert_eq!(snapshot["vertex_count"], 1801);
        assert_eq!(
            snapshot["aggregate_raw_readback_bytes_including_repeats"],
            327680
        );
        for fixture in &fixtures {
            validate_palette(&fixture.palette).unwrap();
            for vertex in 0..fixture.positions.len() {
                let expected = evaluate(
                    &fixture.palette,
                    fixture.positions[vertex],
                    fixture.indices[vertex].map(u32::from),
                    fixture.weights[vertex],
                )
                .unwrap();
                for (coordinate, &actual) in fixture.engine_positions[vertex].iter().enumerate() {
                    assert!(
                        (f64::from(actual) - expected.xyz[coordinate]).abs()
                            <= expected.t[coordinate]
                    );
                    assert_eq!(
                        expected.t[coordinate],
                        ABSOLUTE_FLOOR + GAMMA64 * expected.s[coordinate]
                    );
                }
            }
        }
        assert_eq!(
            evaluate(
                &[Affine::IDENTITY.to_cols()],
                [0., -0., 0.],
                [65535, 0, 65535, 65535],
                [-0., 1., 0., 0.]
            )
            .unwrap()
            .xyz,
            [0.; 3]
        );
    }

    #[test]
    fn invalid_numeric_domains_and_non_normal_arithmetic_fail() {
        let identity = Affine::IDENTITY.to_cols();
        for value in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::MIN_POSITIVE,
            POSITION_MIN / 2.,
            65.,
        ] {
            assert!(
                evaluate(
                    &[identity],
                    [value, 1., 2.],
                    [0, 65535, 65535, 65535],
                    [1., 0., 0., 0.]
                )
                .is_err()
            );
        }
        for weight in [-1., 1.01, WEIGHT_MIN / 2., f32::NAN, f32::INFINITY] {
            assert!(evaluate(&[identity], [1.; 3], [0; 4], [weight, 0., 0., 0.]).is_err());
        }
        assert!(evaluate(&[identity], [1.; 3], [0; 4], [0.; 4]).is_err());
        assert!(evaluate(&[identity], [1.; 3], [0; 4], [0.2; 4]).is_err());
        assert!(evaluate(&[identity], [1.; 3], [65536, 0, 0, 0], [0., 1., 0., 0.]).is_err());
        assert!(evaluate(&[identity], [1.; 3], [1, 0, 0, 0], [1., 0., 0., 0.]).is_err());
        let mut matrix = identity;
        matrix[0] = 17.;
        assert!(validate_palette(&[matrix]).is_err());
        matrix = identity;
        matrix[12] = 65.;
        assert!(validate_palette(&[matrix]).is_err());
        matrix = identity;
        matrix[0] = POSITION_MIN / 2.;
        assert!(validate_palette(&[matrix]).is_err());
        matrix = identity;
        matrix[3] = POSITION_MIN;
        assert!(validate_palette(&[matrix]).is_err());
        matrix = identity;
        matrix[0] = 0.;
        assert!(validate_palette(&[matrix]).is_err());
        matrix = identity;
        matrix[0] = f32::MAX;
        assert!(
            preflight(&[matrix], [64.; 3], [0; 4], [1., 0., 0., 0.]).is_err(),
            "reject before product overflow even if weighted result could be small"
        );
        let mut stats = ScheduleStats::default();
        assert!(stats.intermediate(f32::INFINITY).is_err());
        assert!(stats.intermediate(f32::from_bits(1)).is_err());
        assert!(stats.intermediate(-0.).is_ok());
        assert!(stats.intermediate(f32::MIN_POSITIVE).is_ok());
    }
}
