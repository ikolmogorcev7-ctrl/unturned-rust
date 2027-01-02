use super::*;
use serde_json::Value;

const FIXTURES: &str = include_str!("../../../../../docs/agents/agent-3/gpu009/fixtures.json");

fn input() -> Input {
    Input {
        normal: [0.0, 0.0, -1.0],
        light_direction: [0.0, 1.0, 0.0],
        view_direction: [1.0, 0.0, 0.0],
        albedo: [0.25, 0.5, 0.75],
        specular: [0.125, 0.25, 0.5],
        smoothness: 0.875,
        light_rgb: [2.0, 4.0, 8.0],
        indirect_diffuse: [1.0, 3.0, 5.0],
    }
}

fn word(bytes: &[u8], index: usize) -> u32 {
    u32::from_le_bytes(bytes[index * 4..index * 4 + 4].try_into().unwrap())
}

fn put_word(bytes: &mut [u8], index: usize, bits: u32) {
    bytes[index * 4..index * 4 + 4].copy_from_slice(&bits.to_le_bytes());
}

fn sentinel_wire() -> Vec<u8> {
    // Independent wire sentinels. These are deliberately not BRDF values:
    // every active component gets a unique number, exposing slot/lane swaps.
    let slots: [[f32; 4]; 20] = [
        [1.0, 2.0, 3.0, 0.0],
        [4.0, 0.0, 0.0, 0.0],
        [5.0, 6.0, 7.0, 0.0],
        [8.0, 0.0, 0.0, 0.0],
        [9.0, 0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0, 0.0],
        [11.0, 0.0, 0.0, 0.0],
        [12.0, 0.0, 0.0, 0.0],
        [13.0, 0.0, 0.0, 0.0],
        [14.0, 0.0, 0.0, 0.0],
        [15.0, 0.0, 0.0, 0.0],
        [16.0, 0.0, 0.0, 0.0],
        [17.0, 0.0, 0.0, 0.0],
        [18.0, 19.0, 20.0, 0.0],
        [21.0, 0.0, 0.0, 0.0],
        [22.0, 23.0, 24.0, 0.0],
        [25.0, 26.0, 27.0, 0.0],
        [28.0, 29.0, 30.0, 0.0],
        [31.0, 32.0, 33.0, 0.0],
        [34.0, 0.0, 0.0, 0.0],
    ];
    slots
        .into_iter()
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect()
}

#[test]
fn header_is_separate_little_endian_versioned_and_bounded() {
    let header = ProbeHeader::new(1).unwrap();
    assert_eq!(VERSION, 1);
    assert_eq!(WORKGROUP_SIZE, 64);
    assert_eq!(
        header.to_bytes(),
        [1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(ProbeHeader::from_bytes(&header.to_bytes()), Ok(header));
    assert_eq!(header.input_byte_len(), 112);
    assert_eq!(header.output_byte_len(), 320);
    assert_eq!(header.workgroups_x(), 1);
    let maximum = ProbeHeader::new(64).unwrap();
    assert_eq!(maximum.count(), MAX_CASES);
    assert_eq!(maximum.input_byte_len(), 7168);
    assert_eq!(maximum.output_byte_len(), 20480);
    assert_eq!(maximum.workgroups_x(), 1);
    for count in [0, 65, usize::MAX] {
        assert_eq!(
            ProbeHeader::new(count),
            Err(ProbeError::InvalidCaseCount(count))
        );
    }
    for length in [0, 15, 17] {
        assert_eq!(
            ProbeHeader::from_bytes(&vec![0; length]),
            Err(ProbeError::HeaderLength {
                expected: 16,
                actual: length
            })
        );
    }
    for version in [0, 2, u32::MAX] {
        let mut bytes = header.to_bytes();
        put_word(&mut bytes, 1, version);
        assert_eq!(
            ProbeHeader::from_bytes(&bytes),
            Err(ProbeError::UnsupportedVersion(version))
        );
    }
    for reserved in 2..4 {
        let mut bytes = header.to_bytes();
        put_word(&mut bytes, reserved, 1);
        assert_eq!(
            ProbeHeader::from_bytes(&bytes),
            Err(ProbeError::ReservedHeaderWord {
                word: reserved,
                value: 1
            })
        );
    }
    let mut reversed_count = header.to_bytes();
    reversed_count[..4].copy_from_slice(&[0, 0, 0, 1]);
    assert_eq!(
        ProbeHeader::from_bytes(&reversed_count),
        Err(ProbeError::InvalidCaseCount(0x0100_0000))
    );
}

#[test]
fn input_vec4_order_and_specular_smoothness_slot_have_exact_wire_bits() {
    let packed = pack_inputs(&[input()]).unwrap();
    assert_eq!(packed.header().count(), 1);
    assert_eq!(packed.bytes().len(), INPUT_CASE_BYTES);
    // Literal IEEE754 words, independently written from the ABI definition.
    let expected = [
        [0, 0, 0xbf80_0000, 0],
        [0, 0x3f80_0000, 0, 0],
        [0x3f80_0000, 0, 0, 0],
        [0x3e80_0000, 0x3f00_0000, 0x3f40_0000, 0],
        [0x3e00_0000, 0x3e80_0000, 0x3f00_0000, 0x3f60_0000],
        [0x4000_0000, 0x4080_0000, 0x4100_0000, 0],
        [0x3f80_0000, 0x4040_0000, 0x40a0_0000, 0],
    ];
    for (index, bits) in expected.into_iter().flatten().enumerate() {
        assert_eq!(word(packed.bytes(), index), bits, "wire word {index}");
    }
    assert_eq!(&packed.bytes()[8..12], &[0, 0, 128, 191]);
}

#[test]
fn explicit_f32_quantization_preserves_sign_and_does_not_renormalize() {
    let mut scenario = input();
    scenario.normal = [0.8660254037844386, 0.0, 0.5];
    let half_ulp = 2.0_f64.powi(-25);
    scenario.albedo = [0.5 + half_ulp, 0.5 + 3.0 * half_ulp, -0.0];
    let packed = pack_inputs(&[scenario]).unwrap();
    assert_eq!(word(packed.bytes(), 0), 0x3f5d_b3d7);
    assert_eq!(word(packed.bytes(), 2), 0x3f00_0000);
    assert_eq!(
        word(packed.bytes(), 12),
        0x3f00_0000,
        "even midpoint rounds down"
    );
    assert_eq!(
        word(packed.bytes(), 13),
        0x3f00_0002,
        "odd midpoint rounds up"
    );
    assert_eq!(
        word(packed.bytes(), 14),
        0x8000_0000,
        "active negative zero survives"
    );
    let x = f64::from(f32::from_bits(word(packed.bytes(), 0)));
    assert_ne!(
        x * x + 0.25,
        1.0,
        "wire unit length is not silently repaired"
    );
}

#[test]
fn input_count_and_all_oracle_inputs_are_validated_before_packing() {
    assert!(matches!(
        pack_inputs(&[]),
        Err(ProbeError::InvalidCaseCount(0))
    ));
    assert!(matches!(
        pack_inputs(&[input(); 65]),
        Err(ProbeError::InvalidCaseCount(65))
    ));
    let mut invalid = input();
    invalid.indirect_diffuse[2] = f64::NAN;
    assert!(matches!(
        pack_inputs(&[input(), invalid]),
        Err(ProbeError::InvalidInput {
            case: 1,
            source: ReferenceError::NonFinite("indirect_diffuse")
        })
    ));
    invalid = input();
    invalid.normal = [0.0; 3];
    assert!(matches!(
        pack_inputs(&[invalid]),
        Err(ProbeError::InvalidInput {
            case: 0,
            source: ReferenceError::NotUnit("normal")
        })
    ));
    invalid = input();
    invalid.smoothness = 1.0 + f64::EPSILON;
    assert!(matches!(
        pack_inputs(&[invalid]),
        Err(ProbeError::InvalidInput {
            case: 0,
            source: ReferenceError::OutOfRange("smoothness")
        })
    ));
}

#[test]
fn output_trace_order_names_and_lanes_are_independently_identifiable() {
    let bytes = sentinel_wire();
    assert_eq!(bytes.len(), OUTPUT_CASE_BYTES);
    let outputs = decode_readback(ProbeHeader::new(1).unwrap(), &bytes).unwrap();
    let names = [
        "half_direction.x",
        "half_direction.y",
        "half_direction.z",
        "one_minus_reflectivity",
        "diffuse_color.x",
        "diffuse_color.y",
        "diffuse_color.z",
        "perceptual_roughness",
        "roughness",
        "nv",
        "nl",
        "nh",
        "lh",
        "disney_diffuse",
        "diffuse_term",
        "visibility",
        "distribution",
        "fresnel.x",
        "fresnel.y",
        "fresnel.z",
        "specular_term",
        "direct_diffuse.x",
        "direct_diffuse.y",
        "direct_diffuse.z",
        "direct_specular.x",
        "direct_specular.y",
        "direct_specular.z",
        "indirect.x",
        "indirect.y",
        "indirect.z",
        "rgb.x",
        "rgb.y",
        "rgb.z",
        "alpha",
    ];
    for (index, component) in outputs[0].components().iter().enumerate() {
        assert_eq!(component.name, names[index]);
        assert_eq!(
            component.value,
            (index + 1) as f32,
            "active component {index}"
        );
    }
    assert_eq!(outputs[0].lanes()[13], [18.0, 19.0, 20.0, 0.0]);
    assert_eq!(outputs[0].lanes()[18], [31.0, 32.0, 33.0, 0.0]);
    assert_eq!(outputs[0].lanes()[19], [34.0, 0.0, 0.0, 0.0]);
}

#[test]
fn readback_rejects_truncation_trailing_data_and_over_budget_buffers() {
    let header = ProbeHeader::new(1).unwrap();
    for length in [0, 319, 321, MAX_READBACK_BYTES + 1] {
        assert_eq!(
            decode_readback(header, &vec![0; length]),
            Err(ProbeError::ReadbackLength {
                expected: 320,
                actual: length
            })
        );
    }
    let header = ProbeHeader::new(2).unwrap();
    assert_eq!(
        decode_readback(header, &sentinel_wire()),
        Err(ProbeError::ReadbackLength {
            expected: 640,
            actual: 320
        })
    );
}

#[test]
fn every_output_lane_rejects_nan_and_both_infinities() {
    let header = ProbeHeader::new(1).unwrap();
    for index in 0..80 {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut bytes = vec![0; 320];
            put_word(&mut bytes, index, value.to_bits());
            assert!(matches!(decode_readback(header, &bytes),
                Err(ProbeError::NonFiniteReadback { case: 0, lane, .. }) if lane == index % 4));
        }
    }
    let mut bytes = vec![0; 640];
    put_word(&mut bytes, 80 + 11 * 4, f32::INFINITY.to_bits());
    assert_eq!(
        decode_readback(ProbeHeader::new(2).unwrap(), &bytes),
        Err(ProbeError::NonFiniteReadback {
            case: 1,
            field: "visibility",
            lane: 0
        })
    );
}

#[test]
fn every_reserved_lane_requires_zero_bits_but_active_signed_zero_is_valid() {
    for slot in 0..20 {
        let active = if [0, 2, 13, 15, 16, 17, 18].contains(&slot) {
            3
        } else {
            1
        };
        for lane in active..4 {
            for bits in [1, 1.0_f32.to_bits(), (-0.0_f32).to_bits()] {
                let mut bytes = vec![0; 320];
                put_word(&mut bytes, slot * 4 + lane, bits);
                assert!(
                    matches!(decode_readback(ProbeHeader::new(1).unwrap(), &bytes),
                    Err(ProbeError::NonZeroPadding { case: 0, lane: actual, bits: actual_bits, .. })
                        if actual == lane && actual_bits == bits)
                );
            }
        }
    }
    let mut bytes = vec![0; 320];
    put_word(&mut bytes, 0, (-0.0_f32).to_bits());
    put_word(&mut bytes, 19 * 4, f32::MAX.to_bits());
    let outputs = decode_readback(ProbeHeader::new(1).unwrap(), &bytes).unwrap();
    assert_eq!(
        outputs[0].components()[0].value.to_bits(),
        (-0.0_f32).to_bits()
    );
    assert_eq!(outputs[0].components()[33].value, f32::MAX);
    // Protocol checks do not invent a numeric BRDF/alpha comparator or clamp.
}

#[test]
fn maximum_batch_respects_storage_budgets_and_retains_all_cases() {
    let packed = pack_inputs(&[input(); MAX_CASES]).unwrap();
    assert_eq!(packed.bytes().len(), MAX_INPUT_BYTES);
    assert_eq!(packed.header().to_bytes()[0], 64);
    let one = sentinel_wire();
    let bytes = one.repeat(MAX_CASES);
    assert_eq!(bytes.len(), MAX_READBACK_BYTES);
    let outputs = decode_readback(packed.header(), &bytes).unwrap();
    assert_eq!(outputs.len(), MAX_CASES);
    for case in outputs {
        assert_eq!(case.components()[33].value, 34.0);
    }
}

#[test]
fn independent_gpu009_fixtures_are_protocol_data_without_shading_or_comparison() {
    let pack: Value = serde_json::from_str(FIXTURES).unwrap();
    assert_eq!(pack["schema"], "gpu009-brdf1-independent-v1");
    let cases = pack["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 28);
    let inputs: Vec<Input> = cases
        .iter()
        .map(|case| serde_json::from_value(case["input"].clone()).unwrap())
        .collect();
    let packed = pack_inputs(&inputs).unwrap();
    assert_eq!(packed.bytes().len(), 28 * 112);
    // Encode authored expected only as supplied wire data. No Rust evaluate is
    // called, and f32 quantization here does not validate any future GPU result.
    let trace_order = [
        "half_direction",
        "one_minus_reflectivity",
        "diffuse_color",
        "perceptual_roughness",
        "roughness",
        "nv",
        "nl",
        "nh",
        "lh",
        "disney_diffuse",
        "diffuse_term",
        "visibility",
        "distribution",
        "fresnel",
        "specular_term",
        "direct_diffuse",
        "direct_specular",
        "indirect",
        "rgb",
        "alpha",
    ];
    let mut bytes = Vec::new();
    for case in cases {
        for name in trace_order {
            let value = &case["expected"][name];
            let mut lanes = [0.0_f32; 4];
            if let Some(vector) = value.as_array() {
                assert_eq!(vector.len(), 3);
                for (lane, value) in lanes.iter_mut().zip(vector) {
                    *lane = value.as_f64().unwrap() as f32;
                }
            } else {
                lanes[0] = value.as_f64().unwrap() as f32;
            }
            for lane in lanes {
                bytes.extend_from_slice(&lane.to_le_bytes());
            }
        }
    }
    let outputs = decode_readback(packed.header(), &bytes).unwrap();
    assert_eq!(outputs.len(), 28);
    for (case, output) in cases.iter().zip(outputs) {
        for component in output.components() {
            let expected = if let Some((field, lane)) = component.name.split_once('.') {
                let lane = match lane {
                    "x" => 0,
                    "y" => 1,
                    "z" => 2,
                    _ => unreachable!(),
                };
                case["expected"][field][lane].as_f64().unwrap()
            } else {
                case["expected"][component.name].as_f64().unwrap()
            };
            assert_eq!(component.value.to_bits(), (expected as f32).to_bits());
        }
    }
}
