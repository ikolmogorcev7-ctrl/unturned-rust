use super::*;

#[test]
fn malformed_wire_and_valid_wrong_math_are_distinct() {
    let fixtures = cases();
    let header = wire::ProbeHeader::new(1).unwrap();
    let zero = vec![0; wire::OUTPUT_CASE_BYTES];
    let report = measure(header, &zero, &fixtures[..1]).unwrap();
    assert!(report.wrong_math_components > 0);
    assert_eq!(report.component_count, 34);
    let mut malformed = zero.clone();
    malformed[12..16].copy_from_slice(&(-0.0_f32).to_le_bytes());
    assert!(matches!(
        measure(header, &malformed, &fixtures[..1]),
        Err(CheckError::MalformedWire(
            wire::ProbeError::NonZeroPadding { .. }
        ))
    ));
    malformed[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(matches!(
        measure(header, &malformed, &fixtures[..1]),
        Err(CheckError::MalformedWire(
            wire::ProbeError::NonFiniteReadback { .. }
        ))
    ));
    assert!(matches!(
        measure(header, &zero[..zero.len() - 1], &fixtures[..1]),
        Err(CheckError::MalformedWire(
            wire::ProbeError::ReadbackLength { .. }
        ))
    ));
}

#[test]
fn gpu_criterion_is_separate_and_quantization_is_not_repaired() {
    assert_eq!(GPU_ABSOLUTE, 2e-5);
    assert_eq!(GPU_RELATIVE, 3e-4);
    let fixtures = cases();
    let packed =
        wire::pack_inputs(&fixtures.iter().map(|case| case.input).collect::<Vec<_>>()).unwrap();
    assert_eq!(packed.header().count(), 28);
    assert_eq!(packed.bytes().len(), 28 * 112);
    assert_eq!(packed.header().output_byte_len(), 28 * 320);
    assert_eq!(packed.header().workgroups_x(), 1);
    for (bytes, case) in packed.bytes().as_chunks::<112>().0.iter().zip(&fixtures) {
        for (slot, vector) in [
            case.input.normal,
            case.input.light_direction,
            case.input.view_direction,
        ]
        .iter()
        .enumerate()
        {
            for (lane, source) in vector.iter().enumerate() {
                let offset = slot * 16 + lane * 4;
                let actual = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
                assert_eq!(actual, (*source as f32).to_bits());
            }
            assert_eq!(&bytes[slot * 16 + 12..slot * 16 + 16], &[0; 4]);
        }
    }
    assert!(wire::pack_inputs(&[]).is_err());
    assert!(wire::ProbeHeader::new(65).is_err());
}
