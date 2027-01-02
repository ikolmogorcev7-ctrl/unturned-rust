use super::{Input, ReferenceError, Trace, evaluate};
use serde_json::Value;

const FIXTURES: &str = include_str!("../../../../../docs/agents/agent-3/gpu009/fixtures.json");
const GPU008: &str = include_str!("../../../../../docs/agents/agent-3/gpu008/references.json");
const VECTOR_FIELDS: [&str; 7] = [
    "normal",
    "light_direction",
    "view_direction",
    "albedo",
    "specular",
    "light_rgb",
    "indirect_diffuse",
];

fn input() -> Input {
    Input {
        normal: [0.0, 0.0, 1.0],
        light_direction: [0.0, 0.0, 1.0],
        view_direction: [0.0, 0.0, 1.0],
        albedo: [0.8, 0.4, 0.2],
        specular: [0.1, 0.2, 0.3],
        smoothness: 0.5,
        light_rgb: [1.0; 3],
        indirect_diffuse: [0.25; 3],
    }
}

fn vector_mut(input: &mut Input, field: usize) -> &mut [f64; 3] {
    match field {
        0 => &mut input.normal,
        1 => &mut input.light_direction,
        2 => &mut input.view_direction,
        3 => &mut input.albedo,
        4 => &mut input.specular,
        5 => &mut input.light_rgb,
        6 => &mut input.indirect_diffuse,
        _ => panic!("Invalid vector field in test"),
    }
}

fn assert_close(actual: f64, expected: f64) {
    assert!(actual.is_finite() && expected.is_finite());
    let tolerance = 2e-10 + 2e-10 * expected.abs();
    assert!(
        (actual - expected).abs() <= tolerance,
        "actual={actual:.17e}, expected={expected:.17e}, tolerance={tolerance:.17e}"
    );
}

fn assert_vector(actual: [f64; 3], expected: [f64; 3]) {
    for (a, e) in actual.into_iter().zip(expected) {
        assert_close(a, e);
    }
}

fn assert_finite_trace(trace: Trace) {
    fn numbers(value: &Value) {
        match value {
            Value::Object(object) => object.values().for_each(numbers),
            Value::Array(array) => array.iter().for_each(numbers),
            Value::Number(number) => assert!(number.as_f64().unwrap().is_finite()),
            _ => panic!("Trace contained a non-number (including serialized NaN/Inf)"),
        }
    }
    numbers(&serde_json::to_value(trace).unwrap());
}

#[derive(Default)]
struct ErrorMetrics {
    scalars: usize,
    max_absolute: f64,
    max_tolerance_fraction: f64,
    largest_absolute_path: String,
}

fn compare_values(
    actual: &Value,
    expected: &Value,
    path: &str,
    absolute: f64,
    relative: f64,
    metrics: &mut ErrorMetrics,
) {
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => {
            assert_eq!(
                a.keys().collect::<Vec<_>>(),
                e.keys().collect::<Vec<_>>(),
                "{path}"
            );
            for (key, value) in e {
                compare_values(
                    &a[key],
                    value,
                    &format!("{path}/{key}"),
                    absolute,
                    relative,
                    metrics,
                );
            }
        }
        (Value::Array(a), Value::Array(e)) => {
            assert_eq!(a.len(), e.len(), "{path}");
            for (i, (a, e)) in a.iter().zip(e).enumerate() {
                compare_values(a, e, &format!("{path}/{i}"), absolute, relative, metrics);
            }
        }
        (Value::Number(a), Value::Number(e)) => {
            let a = a.as_f64().expect("finite actual number");
            let e = e.as_f64().expect("finite independent expected number");
            assert!(a.is_finite() && e.is_finite(), "{path}");
            let delta = (a - e).abs();
            let allowed = absolute + relative * e.abs();
            assert!(
                delta <= allowed,
                "{path}: actual={a:.17e}, expected={e:.17e}, delta={delta:.17e}, allowed={allowed:.17e}"
            );
            metrics.scalars += 1;
            if delta > metrics.max_absolute {
                metrics.max_absolute = delta;
                metrics.largest_absolute_path = path.to_owned();
            }
            metrics.max_tolerance_fraction = metrics.max_tolerance_fraction.max(delta / allowed);
        }
        _ => panic!("Expected equal numeric trace shapes at {path}"),
    }
}

#[test]
fn full_traces_match_independent_decimal_fixtures() {
    let pack: Value = serde_json::from_str(FIXTURES).expect("Independent fixture JSON");
    assert_eq!(pack["schema"], "gpu009-brdf1-independent-v1");
    assert_eq!(pack["unity_version"], "2022.3.62f3");
    let absolute = pack["absolute_tolerance"]
        .as_f64()
        .expect("absolute tolerance");
    let relative = pack["relative_tolerance"]
        .as_f64()
        .expect("relative tolerance");
    assert_eq!(absolute, 2e-10);
    assert_eq!(relative, 2e-10);
    let cases = pack["cases"].as_array().expect("fixture cases");
    assert_eq!(cases.len(), 28, "Versioned independent fixture inventory");
    let mut ids = std::collections::BTreeSet::new();
    let mut metrics = ErrorMetrics::default();
    for case in cases {
        let id = case["id"].as_str().expect("fixture identity");
        assert!(ids.insert(id), "Duplicate fixture identity {id}");
        let input: Input =
            serde_json::from_value(case["input"].clone()).expect("typed oracle input");
        let trace: Trace = evaluate(input).unwrap_or_else(|error| panic!("{id}: {error:?}"));
        let actual = serde_json::to_value(trace).expect("trace numbers");
        assert_eq!(
            case["expected"].as_object().expect("expected trace").len(),
            20
        );
        compare_values(
            &actual,
            &case["expected"],
            id,
            absolute,
            relative,
            &mut metrics,
        );
    }
    assert_eq!(
        metrics.scalars, 952,
        "All 34 numeric trace components of every case"
    );
    println!(
        "GPU009 independent_cases={} trace_components={} abs_tolerance={absolute:.17e} rel_tolerance={relative:.17e} max_absolute_error={:.17e} max_tolerance_fraction={:.17e} largest_absolute_path={}",
        cases.len(),
        metrics.scalars,
        metrics.max_absolute,
        metrics.max_tolerance_fraction,
        metrics.largest_absolute_path
    );
}

#[test]
fn every_input_component_rejects_nonfinite_values_before_shading() {
    let mut rejected = 0;
    for (field, name) in VECTOR_FIELDS.into_iter().enumerate() {
        for component in 0..3 {
            for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                let mut bad = input();
                vector_mut(&mut bad, field)[component] = value;
                assert_eq!(evaluate(bad).unwrap_err(), ReferenceError::NonFinite(name));
                rejected += 1;
            }
        }
    }
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut bad = input();
        bad.smoothness = value;
        assert_eq!(
            evaluate(bad).unwrap_err(),
            ReferenceError::NonFinite("smoothness")
        );
        rejected += 1;
    }
    assert_eq!(rejected, 66);
}

#[test]
fn directions_are_checked_without_implicit_normalization() {
    for (field, name) in VECTOR_FIELDS[..3].iter().enumerate() {
        for direction in [
            [0.0; 3],
            [0.5, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [f64::MAX, 0.0, 0.0],
            [0.0, 0.0, 1.0 + 1e-11],
        ] {
            let mut bad = input();
            *vector_mut(&mut bad, field) = direction;
            assert_eq!(evaluate(bad).unwrap_err(), ReferenceError::NotUnit(name));
        }
    }
    // Inside the documented length-squared tolerance, vectors remain as supplied.
    // Source nv uses abs rather than an extra saturate/renormalize operation.
    let mut near_unit = input();
    near_unit.normal[2] += 2e-13;
    near_unit.view_direction[2] += 2e-13;
    let trace = evaluate(near_unit).expect("within unit-vector tolerance");
    assert!(trace.nv > 1.0);
}

#[test]
fn bounded_scenario_ranges_are_closed_and_never_silently_clamped() {
    for (field, name) in VECTOR_FIELDS.iter().enumerate().skip(3) {
        let upper: f64 = if field < 5 { 1.0 } else { 16.0 };
        for component in 0..3 {
            for outside in [
                -f64::MIN_POSITIVE,
                f64::from_bits(upper.to_bits() + 1),
                f64::MAX,
            ] {
                let mut bad = input();
                vector_mut(&mut bad, field)[component] = outside;
                assert_eq!(evaluate(bad).unwrap_err(), ReferenceError::OutOfRange(name));
            }
            for boundary in [0.0, upper] {
                let mut valid = input();
                vector_mut(&mut valid, field)[component] = boundary;
                assert!(
                    evaluate(valid).is_ok(),
                    "{name}/{component} boundary {boundary}"
                );
            }
        }
    }
    for smoothness in [-f64::MIN_POSITIVE, f64::from_bits(1.0_f64.to_bits() + 1)] {
        let mut bad = input();
        bad.smoothness = smoothness;
        assert_eq!(
            evaluate(bad).unwrap_err(),
            ReferenceError::OutOfRange("smoothness")
        );
    }
    for smoothness in [0.0, 1.0] {
        let mut valid = input();
        valid.smoothness = smoothness;
        assert!(evaluate(valid).is_ok());
    }
}

#[test]
fn source_dot_clamps_preserve_abs_view_and_backlight_indirect() {
    let mut back = input();
    back.normal = [0.0, 0.0, -1.0];
    let trace = evaluate(back).unwrap();
    assert_eq!(trace.nv, 1.0);
    assert_eq!(trace.nl, 0.0);
    assert_eq!(trace.nh, 0.0);
    assert_vector(trace.direct_diffuse, [0.0; 3]);
    assert_vector(trace.direct_specular, [0.0; 3]);
    assert_vector(trace.rgb, [0.14, 0.07, 0.035]);

    let mut roundoff = input();
    roundoff.normal[2] += 2e-13;
    roundoff.light_direction[2] += 2e-13;
    roundoff.view_direction[2] += 2e-13;
    let trace = evaluate(roundoff).unwrap();
    assert!(trace.nv > 1.0);
    assert_eq!(trace.nl, 1.0);
    assert_eq!(trace.nh, 1.0);
    assert_eq!(trace.lh, 1.0);

    // Valid unit-length roundoff can make L+V point slightly away from L.
    // Keep source's lower lh/nh clamps instead of replacing its safe-half rule.
    let mut cancellation = input();
    cancellation.light_direction[2] -= 2e-13;
    cancellation.view_direction[2] = -(1.0 + 2e-13);
    let trace = evaluate(cancellation).unwrap();
    assert_eq!(trace.nh, 0.0);
    assert_eq!(trace.lh, 0.0);
}

#[test]
fn zero_and_near_opposite_half_vectors_stay_finite_without_unit_fallback() {
    let mut opposite = input();
    opposite.view_direction = [0.0, 0.0, -1.0];
    let trace = evaluate(opposite).unwrap();
    assert_eq!(trace.half_direction, [0.0; 3]);
    assert_eq!(trace.nh, 0.0);
    assert_eq!(trace.lh, 0.0);
    assert_finite_trace(trace);

    let mut near = input();
    near.light_direction = [0.01, 0.0, 0.9999499987499375];
    near.view_direction = [0.0, 0.0, -1.0];
    let trace = evaluate(near).unwrap();
    let h = trace.half_direction;
    let half_length_squared = h[0] * h[0] + h[1] * h[1] + h[2] * h[2];
    assert!(half_length_squared > 0.1 && half_length_squared < 0.11);
    assert_close(h[0], 0.31622776601683794);

    let mut grazing = input();
    grazing.light_direction = [1.0, 0.0, 0.0];
    grazing.view_direction = [1.0, 0.0, 0.0];
    let trace = evaluate(grazing).unwrap();
    assert_close(trace.visibility, 50000.0);
    assert_eq!(trace.specular_term, 0.0);
    assert_eq!(trace.diffuse_term, 0.0);
    assert_vector(trace.rgb, [0.14, 0.07, 0.035]);
}

#[test]
fn opaque_linear_output_keeps_hdr_values_and_colored_highlights() {
    let mut indirect_only = input();
    indirect_only.albedo = [1.0; 3];
    indirect_only.specular = [0.0; 3];
    indirect_only.light_rgb = [0.0; 3];
    indirect_only.indirect_diffuse = [16.0; 3];
    let trace = evaluate(indirect_only).unwrap();
    assert_eq!(trace.rgb, [16.0; 3]);
    assert_eq!(trace.alpha, 1.0);

    // A nonzero G/B channel must keep highlights, even if specular.R is zero.
    for channel in 0..3 {
        let mut colored = input();
        colored.specular = [0.0; 3];
        colored.specular[channel] = 1.0;
        colored.smoothness = 1.0;
        colored.light_rgb = [16.0; 3];
        let trace = evaluate(colored).unwrap();
        assert_eq!(trace.one_minus_reflectivity, 0.0);
        assert_eq!(trace.diffuse_color, [0.0; 3]);
        assert_eq!(trace.indirect, [0.0; 3]);
        assert!(trace.specular_term > 0.0);
        assert!(trace.rgb[channel] > 1.0);
        for (i, color) in trace.rgb.into_iter().enumerate() {
            assert_eq!(color > 0.0, i == channel);
        }
        assert_eq!(trace.alpha, 1.0);
    }
    let mut negative_zero = input();
    negative_zero.specular = [-0.0, 0.0, -0.0];
    assert_eq!(evaluate(negative_zero).unwrap().specular_term, 0.0);
}

#[test]
fn gpu008_scalar_projections_match_without_replacing_disney_by_lambert() {
    let pack: Value = serde_json::from_str(GPU008).expect("GPU008 scalar references");
    assert_eq!(pack["schema"], "gpu008-independent-numeric-references-v1");
    let cases = pack["cases"].as_array().unwrap();
    let find = |id: &str| {
        cases
            .iter()
            .find(|case| case["id"] == id)
            .unwrap_or_else(|| panic!("Missing GPU008 {id}"))
    };
    for (id, direction) in [
        ("brdf1-front-spec0", [0.0, 0.0, 1.0]),
        (
            "brdf1-oblique-spec0-not-lambert",
            [0.8660254037844386, 0.0, 0.5],
        ),
    ] {
        let reference = find(id);
        let mut scenario = input();
        scenario.light_direction = direction;
        scenario.view_direction = direction;
        scenario.albedo = [1.0; 3];
        scenario.specular = [0.0; 3];
        scenario.smoothness = 0.0;
        scenario.indirect_diffuse = [0.0; 3];
        let trace = evaluate(scenario).unwrap();
        assert_close(
            trace.disney_diffuse,
            reference["expected"][0].as_f64().unwrap(),
        );
        assert_close(
            trace.diffuse_term,
            reference["expected"][1].as_f64().unwrap(),
        );
        assert_eq!(trace.specular_term, 0.0);
        if id.contains("oblique") {
            assert!(trace.diffuse_term > trace.nl);
            assert_vector(trace.rgb, [0.5479736328125; 3]);
        }
    }
    for id in ["smooth0", "smooth-half", "smooth1-brdf1-ggx-floor"] {
        let reference = find(id);
        let mut scenario = input();
        scenario.smoothness = reference["smooth"].as_f64().unwrap();
        let trace = evaluate(scenario).unwrap();
        assert_close(
            trace.perceptual_roughness,
            reference["expected"][0].as_f64().unwrap(),
        );
        assert_close(trace.roughness, reference["expected"][2].as_f64().unwrap());
    }
    let reference = find("specular-monochrome-energy");
    let mut scenario = input();
    scenario.albedo = serde_json::from_value(reference["albedo"].clone()).unwrap();
    scenario.specular = serde_json::from_value(reference["spec"].clone()).unwrap();
    let trace = evaluate(scenario).unwrap();
    assert_close(
        trace.one_minus_reflectivity,
        reference["expected"][0].as_f64().unwrap(),
    );
    for i in 0..3 {
        assert_close(
            trace.diffuse_color[i],
            reference["expected"][i + 1].as_f64().unwrap(),
        );
    }
    for id in [
        "alpha-material-and-opaque-output",
        "alpha-repurposed-for-smoothness",
        "alpha0-still-opaque",
    ] {
        assert_close(trace.alpha, find(id)["expected"][1].as_f64().unwrap());
    }
    println!(
        "GPU009 gpu008_projection_cases=9; unsupported metallic/texture/normal branches remain outside this slice"
    );
}
