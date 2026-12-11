//! GPU-009 mathematical oracle, compiled only by renderer's `cfg(test)` module.
//!
//! Source: Unity 2022.3.62f3 Standard BRDF1 + SpecularSetup, linear/high/GGX,
//! monochrome energy conservation, non-Switch visibility, highlights enabled.
//! Exact hashes/branches/notice: docs/agents/agent-3/gpu009/SOURCE_MANIFEST.md and
//! docs/agents/agent-3/gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt (MIT, Unity 2016).
//! This f64 arithmetic reference does not emulate shader half/f32 rounding or
//! select an installed variant. Inputs are resolved linear values, not textures,
//! authored material properties, a shared scene DTO, or runtime lighting proof.

use serde::{Deserialize, Serialize};

#[cfg(test)]
#[path = "brdf_reference/tests.rs"]
mod tests;

type Vector = [f64; 3];

// Preserve the two independent source decimal literals (UnityCG.cginc:6,9),
// rather than substitute mathematical PI or its reciprocal. f64 is intentional.
#[allow(clippy::approx_constant)]
const SOURCE_PI: f64 = 3.14159265359;
#[allow(clippy::approx_constant)]
const SOURCE_INV_PI: f64 = 0.31830988618;
const UNIT_LENGTH_SQUARED_TOLERANCE: f64 = 1e-12;

/// A bounded oracle scenario. N/L/V are already unit world-space directions;
/// L points toward the light and V toward the eye. No implicit renormalization.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    pub normal: Vector,
    pub light_direction: Vector,
    pub view_direction: Vector,
    pub albedo: Vector,
    pub specular: Vector,
    pub smoothness: f64,
    pub light_rgb: Vector,
    /// Already resolved/occluded diffuse irradiance. No SH/probe evaluation.
    pub indirect_diffuse: Vector,
}

/// Intermediate terms make future shader comparisons localizable. RGB remains
/// linear/unclamped; alpha is the chosen opaque output (not sampled alpha).
#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Trace {
    pub half_direction: Vector,
    pub one_minus_reflectivity: f64,
    pub diffuse_color: Vector,
    pub perceptual_roughness: f64,
    pub roughness: f64,
    pub nv: f64,
    pub nl: f64,
    pub nh: f64,
    pub lh: f64,
    pub disney_diffuse: f64,
    pub diffuse_term: f64,
    pub visibility: f64,
    pub distribution: f64,
    pub fresnel: Vector,
    pub specular_term: f64,
    pub direct_diffuse: Vector,
    pub direct_specular: Vector,
    pub indirect: Vector,
    pub rgb: Vector,
    pub alpha: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReferenceError {
    NonFinite(&'static str),
    NotUnit(&'static str),
    OutOfRange(&'static str),
}

fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn pow5(x: f64) -> f64 {
    x * x * x * x * x
}

pub(super) fn validate(input: Input) -> Result<(), ReferenceError> {
    let vectors = [
        ("normal", input.normal),
        ("light_direction", input.light_direction),
        ("view_direction", input.view_direction),
        ("albedo", input.albedo),
        ("specular", input.specular),
        ("light_rgb", input.light_rgb),
        ("indirect_diffuse", input.indirect_diffuse),
    ];
    for (name, value) in vectors {
        if value.iter().any(|component| !component.is_finite()) {
            return Err(ReferenceError::NonFinite(name));
        }
    }
    if !input.smoothness.is_finite() {
        return Err(ReferenceError::NonFinite("smoothness"));
    }
    for (name, value) in &vectors[..3] {
        if (dot(*value, *value) - 1.0).abs() > UNIT_LENGTH_SQUARED_TOLERANCE {
            return Err(ReferenceError::NotUnit(name));
        }
    }
    for (name, value) in &vectors[3..] {
        let upper = if *name == "albedo" || *name == "specular" {
            1.0
        } else {
            16.0
        };
        if value
            .iter()
            .any(|component| !(0.0..=upper).contains(component))
        {
            return Err(ReferenceError::OutOfRange(name));
        }
    }
    if !(0.0..=1.0).contains(&input.smoothness) {
        return Err(ReferenceError::OutOfRange("smoothness"));
    }
    Ok(())
}

/// Full direct BRDF1 plus explicit indirect diffuse for the manifest's slice.
/// The range/unit checks are oracle policy; they are not Unity source clamps.
pub(super) fn evaluate(input: Input) -> Result<Trace, ReferenceError> {
    validate(input)?;
    let sum = std::array::from_fn(|i| input.light_direction[i] + input.view_direction[i]);
    let half_length = dot(sum, sum).max(0.001).sqrt();
    let half_direction = sum.map(|component| component / half_length);
    let nv = dot(input.normal, input.view_direction).abs(); // Source is NOT saturate.
    let nl = dot(input.normal, input.light_direction).clamp(0.0, 1.0);
    let nh = dot(input.normal, half_direction).clamp(0.0, 1.0);
    let lh = dot(input.light_direction, half_direction).clamp(0.0, 1.0);

    // SpecularSetup -> EnergyConservationBetweenDiffuseAndSpecular (target>=30).
    let strength = input.specular[0]
        .max(input.specular[1])
        .max(input.specular[2]);
    let one_minus_reflectivity = 1.0 - strength;
    let diffuse_color = input.albedo.map(|color| color * one_minus_reflectivity);
    let perceptual_roughness = 1.0 - input.smoothness;
    let roughness = (perceptual_roughness * perceptual_roughness).max(0.002);

    let fd90 = 0.5 + 2.0 * lh * lh * perceptual_roughness;
    let disney_diffuse =
        (1.0 + (fd90 - 1.0) * pow5(1.0 - nl)) * (1.0 + (fd90 - 1.0) * pow5(1.0 - nv));
    let diffuse_term = disney_diffuse * nl;

    // Active SmithJointGGX approximation (#else), not the disabled sqrt form.
    let lambda_v = nl * (nv * (1.0 - roughness) + roughness);
    let lambda_l = nv * (nl * (1.0 - roughness) + roughness);
    let visibility = 0.5 / (lambda_v + lambda_l + 1e-5);
    let a2 = roughness * roughness;
    let d = (nh * a2 - nh) * nh + 1.0;
    let distribution = SOURCE_INV_PI * a2 / (d * d + 1e-7);
    let specular_term = if input.specular.iter().any(|color| *color != 0.0) {
        (visibility * distribution * SOURCE_PI * nl).max(0.0)
    } else {
        0.0
    };
    let fresnel = input
        .specular
        .map(|color| color + (1.0 - color) * pow5(1.0 - lh));
    let direct_diffuse =
        std::array::from_fn(|i| diffuse_color[i] * input.light_rgb[i] * diffuse_term);
    let direct_specular = std::array::from_fn(|i| specular_term * input.light_rgb[i] * fresnel[i]);
    let indirect = std::array::from_fn(|i| diffuse_color[i] * input.indirect_diffuse[i]);
    // Keep source grouping for final RGB; separate contributions are diagnostic.
    // gi.specular is explicitly zero, not inferred from a missing texture/keyword.
    let rgb = std::array::from_fn(|i| {
        diffuse_color[i] * (input.indirect_diffuse[i] + input.light_rgb[i] * diffuse_term)
            + direct_specular[i]
    });
    Ok(Trace {
        half_direction,
        one_minus_reflectivity,
        diffuse_color,
        perceptual_roughness,
        roughness,
        nv,
        nl,
        nh,
        lh,
        disney_diffuse,
        diffuse_term,
        visibility,
        distribution,
        fresnel,
        specular_term,
        direct_diffuse,
        direct_specular,
        indirect,
        rgb,
        alpha: 1.0,
    })
}
