//! GPU-002 test-only mathematical references. This is not a runtime material
//! pipeline, DATA-001 schema, GPU pixel test or original-game parity oracle.
use glam::{DMat3, DVec3};
use serde_json::Value;

fn fixtures() -> Value {
    let data: Value = serde_json::from_str(include_str!("fixtures.json")).unwrap();
    assert_eq!(data["fixture_pack"], "gpu002-synthetic-reference-v1");
    data
}

fn number(value: &Value) -> f64 {
    let number = value.as_f64().expect("finite fixture number");
    assert!(number.is_finite());
    number
}

fn array<const N: usize>(value: &Value) -> [f64; N] {
    let values = value.as_array().unwrap();
    assert_eq!(values.len(), N);
    std::array::from_fn(|i| number(&values[i]))
}

fn close(actual: f64, expected: f64) {
    assert!(actual.is_finite());
    assert!((actual - expected).abs() <= 1e-7, "{actual} != {expected}");
}

fn close_array<const N: usize>(actual: [f64; N], expected: &Value) {
    for (actual, expected) in actual.into_iter().zip(array::<N>(expected)) {
        close(actual, expected);
    }
}

fn decode_srgb(value: f64) -> f64 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn encode_srgb(value: f64) -> f64 {
    if value <= 0.0031308 {
        value * 12.92
    } else {
        1.055 * value.powf(1. / 2.4) - 0.055
    }
}

#[test]
fn srgb_reference_decodes_rgb_and_keeps_alpha_linear() {
    let data = fixtures();
    for case in data["srgb_decode"].as_array().unwrap() {
        let encoded = array::<4>(&case["encoded_rgba8"]).map(|byte| byte / 255.);
        let decoded = std::array::from_fn(|i| {
            if i == 3 {
                encoded[i]
            } else {
                decode_srgb(encoded[i])
            }
        });
        close_array::<4>(decoded, &case["expected_linear_rgba"]);
    }
    for case in data["linear_encode"].as_array().unwrap() {
        let encoded = array::<3>(&case["linear_rgb"]).map(encode_srgb);
        close_array(encoded, &case["expected_srgb"]);
        close_array(
            encoded.map(|channel| (channel * 255.).round()),
            &case["expected_rgb8"],
        );
    }
}

#[test]
fn uv_reference_applies_slot_transform_before_one_optional_v_reflection() {
    for case in fixtures()["uv_transform"].as_array().unwrap() {
        let uv = array::<2>(&case["uv"]);
        let scale = array::<2>(&case["scale"]);
        let offset = array::<2>(&case["offset"]);
        let mut sampled = std::array::from_fn(|i| uv[i] * scale[i] + offset[i]);
        if case["reflect_v_once"].as_bool().unwrap() {
            sampled[1] = 1. - sampled[1];
        }
        close_array::<2>(sampled, &case["expected"]);
    }
}

fn transformed_frame(
    matrix: DMat3,
    normal: DVec3,
    tangent: DVec3,
    sign: f64,
) -> Option<(DVec3, DVec3, f64, DVec3)> {
    let determinant = matrix.determinant();
    if !matrix.is_finite()
        || !determinant.is_finite()
        || determinant == 0.
        || !normal.is_finite()
        || !tangent.is_finite()
        || normal.length_squared() == 0.
        || normal.cross(tangent).length_squared() == 0.
        || (sign != -1. && sign != 1.)
    {
        return None;
    }
    let normal = (matrix.inverse().transpose() * normal).try_normalize()?;
    let tangent = matrix * tangent;
    let tangent = (tangent - normal * normal.dot(tangent)).try_normalize()?;
    let sign = sign * determinant.signum();
    Some((normal, tangent, sign, normal.cross(tangent) * sign))
}

#[test]
fn tangent_reference_handles_nonuniform_scale_and_reflection_once() {
    let data = fixtures();
    let case = &data["tangent_frame"];
    let columns = case["linear_transform_columns"].as_array().unwrap();
    assert_eq!(columns.len(), 3);
    let matrix = DMat3::from_cols_array_2d(&std::array::from_fn(|i| array::<3>(&columns[i])));
    let normal = DVec3::from_array(array(&case["normal"]));
    let tangent = DVec3::from_array(array(&case["tangent"]));
    let (n, t, sign, b) =
        transformed_frame(matrix, normal, tangent, number(&case["tangent_sign"])).unwrap();
    close_array(n.to_array(), &case["expected_normal"]);
    close_array(t.to_array(), &case["expected_tangent"]);
    close(sign, number(&case["expected_sign"]));
    close_array(b.to_array(), &case["expected_bitangent"]);
    for vector in [n, t, b] {
        close(vector.length(), 1.);
    }
    close(n.dot(t), 0.);
    assert!(
        transformed_frame(
            DMat3::from_diagonal(DVec3::new(1., 0., 1.)),
            normal,
            tangent,
            1.
        )
        .is_none()
    );
    assert!(transformed_frame(matrix, DVec3::ZERO, tangent, 1.).is_none());
    assert!(transformed_frame(matrix, normal, normal, 1.).is_none());
}

// A deliberately small reference policy: a named state must resolve to one
// valid material value. Serialized `val` is not a fallback for a missing name.
fn reference_state(case: &Value) -> Option<i64> {
    let name = case["binding"]["name"].as_str().unwrap();
    let value = if name.is_empty() {
        number(&case["binding"]["val"])
    } else {
        let matches: Vec<_> = case["properties"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|property| property["name"].as_str() == Some(name))
            .collect();
        if matches.len() != 1 {
            return None;
        }
        number(&matches[0]["value"])
    };
    if value.fract() != 0.
        || !case["allowed_values"]
            .as_array()
            .unwrap()
            .iter()
            .any(|allowed| number(allowed) == value)
    {
        return None;
    }
    Some(value as i64)
}

#[test]
fn material_bound_state_reference_never_guesses_missing_or_ambiguous_values() {
    for case in fixtures()["state_resolution"].as_array().unwrap() {
        let expected = match case["expected_status"].as_str().unwrap() {
            "resolved" => Some(case["expected_value"].as_i64().unwrap()),
            "pending" => None,
            other => panic!("unknown reference status {other}"),
        };
        assert_eq!(reference_state(case), expected, "{}", case["id"]);
    }
}

fn blend_factor(name: &Value, source_alpha: f64) -> f64 {
    match name.as_str().unwrap() {
        "zero" => 0.,
        "one" => 1.,
        "src_alpha" => source_alpha,
        "one_minus_src_alpha" => 1. - source_alpha,
        other => panic!("unsupported synthetic factor {other}"),
    }
}

#[test]
fn blend_reference_uses_linear_rgb_and_explicit_separate_alpha_factors() {
    for case in fixtures()["linear_blend"].as_array().unwrap() {
        let source = array::<4>(&case["source"]);
        let destination = array::<4>(&case["destination"]);
        let actual = std::array::from_fn(|i| {
            let factors = &case[if i == 3 {
                "alpha_factors"
            } else {
                "rgb_factors"
            }];
            source[i] * blend_factor(&factors[0], source[3])
                + destination[i] * blend_factor(&factors[1], source[3])
        });
        close_array::<4>(actual, &case["expected"]);
    }
}

#[test]
fn alpha_reference_is_mode_specific_and_retains_cutout_boundary() {
    let data = fixtures();
    for case in data["cutout"].as_array().unwrap() {
        assert_eq!(
            number(&case["alpha"]) >= number(&case["cutoff"]),
            case["expected_kept"].as_bool().unwrap()
        );
    }
    for case in data["render_mode_alpha"].as_array().unwrap() {
        let alpha = number(&case["alpha"]);
        let mode = case["mode"].as_str().unwrap();
        let kept = match mode {
            "opaque" | "transparent" => true,
            "cutout" => alpha >= number(&case["cutoff"]),
            other => panic!("unsupported synthetic alpha mode {other}"),
        };
        assert_eq!(kept, case["expected_kept"].as_bool().unwrap(), "{mode}");
        if mode == "transparent" {
            close(alpha, number(&case["expected_alpha_for_blend"]));
        }
    }
}

#[test]
fn diffuse_calibration_is_explicitly_not_an_original_brdf_golden() {
    let data = fixtures();
    assert_eq!(
        data["lighting_scope"],
        "NdotL calibration only; not original Unity Standard BRDF or original lighting golden"
    );
    for case in data["diffuse_calibration"].as_array().unwrap() {
        let normal = DVec3::from_array(array(&case["normal"])).normalize();
        let light = DVec3::from_array(array(&case["to_light"])).normalize();
        let albedo = array::<3>(&case["albedo_linear"]);
        let color = array::<3>(&case["light_linear"]);
        close_array::<3>(
            std::array::from_fn(|i| albedo[i] * color[i] * normal.dot(light).max(0.)),
            &case["expected_linear"],
        );
    }
}

#[test]
fn missing_data_catalog_keeps_null_unresolved_and_missing_channels_distinct() {
    let data = fixtures();
    let cases = data["missing_data"].as_array().unwrap();
    let names: std::collections::BTreeSet<_> = cases
        .iter()
        .map(|case| case["case"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), cases.len());
    assert!(names.contains("explicit-null-texture"));
    assert!(names.contains("unresolved-texture-reference"));
    assert!(names.contains("missing-authored-normal"));
    assert!(names.contains("missing-tangent"));
    assert!(names.contains("unknown-texture-semantic"));
    assert!(cases.iter().all(
        |case| !case["expected"].as_str().unwrap().is_empty() && case["expected"] != "resolved"
    ));
    // This checks catalogue completeness, not a production importer/DTO validator.
}
