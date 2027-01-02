//! BRDF-PROBE-001: bounded test-only compute-probe wire contract.
//!
//! This is an ABI beside the GPU-009 mathematical oracle, not a scene DTO,
//! shader, numerical comparator or production rendering path. Bind it only via
//! renderer's `cfg(test)` module. All wire words are manually little-endian;
//! Rust struct layout/alignment is never used for GPU transfers.
//!
//! Inputs are validated in f64 by the existing oracle policy, then explicitly
//! quantized to f32. No normalization, coordinate reflection or clamps follow
//! that quantization. It can change unit lengths and numerical BRDF results.
//! Independent f64 fixtures are protocol data here, not a GPU tolerance claim.

#![cfg(test)]

use super::brdf_reference::{Input, ReferenceError, validate};
use std::{error::Error, fmt};

#[cfg(test)]
#[path = "brdf_probe_contract/tests.rs"]
mod tests;

pub(super) const VERSION: u32 = 1;
pub(super) const MAX_CASES: usize = 64;
pub(super) const WORKGROUP_SIZE: u32 = 64;
pub(super) const HEADER_BYTES: usize = 16;
pub(super) const INPUT_CASE_BYTES: usize = 7 * 16;
pub(super) const OUTPUT_CASE_BYTES: usize = 20 * 16;
pub(super) const MAX_INPUT_BYTES: usize = MAX_CASES * INPUT_CASE_BYTES;
pub(super) const MAX_READBACK_BYTES: usize = MAX_CASES * OUTPUT_CASE_BYTES;
pub(super) const ACTIVE_COMPONENT_COUNT: usize = 34;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct OutputField {
    name: &'static str,
    active_lanes: usize,
}

// Exactly GPU-009 Trace declaration order. Vector fields occupy xyz, scalars x;
// all other lanes are reserved canonical +0.0 (zero bits), including vector w.
const OUTPUT_FIELDS: [OutputField; 20] = [
    OutputField {
        name: "half_direction",
        active_lanes: 3,
    },
    OutputField {
        name: "one_minus_reflectivity",
        active_lanes: 1,
    },
    OutputField {
        name: "diffuse_color",
        active_lanes: 3,
    },
    OutputField {
        name: "perceptual_roughness",
        active_lanes: 1,
    },
    OutputField {
        name: "roughness",
        active_lanes: 1,
    },
    OutputField {
        name: "nv",
        active_lanes: 1,
    },
    OutputField {
        name: "nl",
        active_lanes: 1,
    },
    OutputField {
        name: "nh",
        active_lanes: 1,
    },
    OutputField {
        name: "lh",
        active_lanes: 1,
    },
    OutputField {
        name: "disney_diffuse",
        active_lanes: 1,
    },
    OutputField {
        name: "diffuse_term",
        active_lanes: 1,
    },
    OutputField {
        name: "visibility",
        active_lanes: 1,
    },
    OutputField {
        name: "distribution",
        active_lanes: 1,
    },
    OutputField {
        name: "fresnel",
        active_lanes: 3,
    },
    OutputField {
        name: "specular_term",
        active_lanes: 1,
    },
    OutputField {
        name: "direct_diffuse",
        active_lanes: 3,
    },
    OutputField {
        name: "direct_specular",
        active_lanes: 3,
    },
    OutputField {
        name: "indirect",
        active_lanes: 3,
    },
    OutputField {
        name: "rgb",
        active_lanes: 3,
    },
    OutputField {
        name: "alpha",
        active_lanes: 1,
    },
];

const COMPONENT_NAMES: [&str; ACTIVE_COMPONENT_COUNT] = [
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum ProbeError {
    InvalidCaseCount(usize),
    HeaderLength {
        expected: usize,
        actual: usize,
    },
    UnsupportedVersion(u32),
    ReservedHeaderWord {
        word: usize,
        value: u32,
    },
    InvalidInput {
        case: usize,
        source: ReferenceError,
    },
    ByteBudgetExceeded,
    AllocationFailed,
    ReadbackLength {
        expected: usize,
        actual: usize,
    },
    NonFiniteReadback {
        case: usize,
        field: &'static str,
        lane: usize,
    },
    NonZeroPadding {
        case: usize,
        field: &'static str,
        lane: usize,
        bits: u32,
    },
}

impl fmt::Display for ProbeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "BRDF probe contract: {self:?}")
    }
}
impl Error for ProbeError {}

/// A separate 16-byte push-constant header, never prefixed to input storage.
/// Empty dispatches are rejected: each batch contains 1..=64 cases.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ProbeHeader {
    count: usize,
}

impl ProbeHeader {
    pub(super) fn new(count: usize) -> Result<Self, ProbeError> {
        if !(1..=MAX_CASES).contains(&count) {
            return Err(ProbeError::InvalidCaseCount(count));
        }
        checked_bytes(count, INPUT_CASE_BYTES, MAX_INPUT_BYTES)?;
        checked_bytes(count, OUTPUT_CASE_BYTES, MAX_READBACK_BYTES)?;
        Ok(Self { count })
    }

    pub(super) fn from_bytes(bytes: &[u8]) -> Result<Self, ProbeError> {
        if bytes.len() != HEADER_BYTES {
            return Err(ProbeError::HeaderLength {
                expected: HEADER_BYTES,
                actual: bytes.len(),
            });
        }
        let version = read_word(bytes, 4);
        if version != VERSION {
            return Err(ProbeError::UnsupportedVersion(version));
        }
        for word in 2..4 {
            let value = read_word(bytes, word * 4);
            if value != 0 {
                return Err(ProbeError::ReservedHeaderWord { word, value });
            }
        }
        Self::new(read_word(bytes, 0) as usize)
    }

    pub(super) fn to_bytes(self) -> [u8; HEADER_BYTES] {
        let mut bytes = [0; HEADER_BYTES];
        bytes[..4].copy_from_slice(&(self.count as u32).to_le_bytes());
        bytes[4..8].copy_from_slice(&VERSION.to_le_bytes());
        bytes
    }

    pub(super) fn count(self) -> usize {
        self.count
    }
    pub(super) fn input_byte_len(self) -> usize {
        self.count * INPUT_CASE_BYTES
    }
    pub(super) fn output_byte_len(self) -> usize {
        self.count * OUTPUT_CASE_BYTES
    }
    pub(super) fn workgroups_x(self) -> u32 {
        (self.count as u32).div_ceil(WORKGROUP_SIZE)
    }
}

fn checked_bytes(count: usize, stride: usize, limit: usize) -> Result<usize, ProbeError> {
    count
        .checked_mul(stride)
        .filter(|&bytes| bytes <= limit)
        .ok_or(ProbeError::ByteBudgetExceeded)
}

#[derive(Debug)]
pub(super) struct PackedInputs {
    header: ProbeHeader,
    bytes: Vec<u8>,
}
impl PackedInputs {
    pub(super) fn header(&self) -> ProbeHeader {
        self.header
    }
    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Pack seven vec4 slots per case: N, L, V, albedo, specular+smoothness,
/// direct light, explicit indirect diffuse. Every other w lane is zero bits.
/// Count, size and every f64 input are checked before retaining an allocation.
pub(super) fn pack_inputs(inputs: &[Input]) -> Result<PackedInputs, ProbeError> {
    let header = ProbeHeader::new(inputs.len())?;
    for (case, input) in inputs.iter().enumerate() {
        validate(*input).map_err(|source| ProbeError::InvalidInput { case, source })?;
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(header.input_byte_len())
        .map_err(|_| ProbeError::AllocationFailed)?;
    for input in inputs {
        let vectors = [
            [input.normal[0], input.normal[1], input.normal[2], 0.0],
            [
                input.light_direction[0],
                input.light_direction[1],
                input.light_direction[2],
                0.0,
            ],
            [
                input.view_direction[0],
                input.view_direction[1],
                input.view_direction[2],
                0.0,
            ],
            [input.albedo[0], input.albedo[1], input.albedo[2], 0.0],
            [
                input.specular[0],
                input.specular[1],
                input.specular[2],
                input.smoothness,
            ],
            [
                input.light_rgb[0],
                input.light_rgb[1],
                input.light_rgb[2],
                0.0,
            ],
            [
                input.indirect_diffuse[0],
                input.indirect_diffuse[1],
                input.indirect_diffuse[2],
                0.0,
            ],
        ];
        for vector in vectors {
            for value in vector {
                // Oracle validation bounds every input within finite f32 range.
                // Do not repair unit lengths after this explicit quantization.
                bytes.extend_from_slice(&(value as f32).to_le_bytes());
            }
        }
    }
    Ok(PackedInputs { header, bytes })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct NamedComponent {
    pub name: &'static str,
    pub value: f32,
}

/// Checked finite output; this type does not certify numerical BRDF correctness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct OutputCase {
    lanes: [[f32; 4]; 20],
}
impl OutputCase {
    pub(super) fn lanes(&self) -> &[[f32; 4]; 20] {
        &self.lanes
    }

    /// Thirty-four active components in Trace declaration order, without padding.
    /// Names use `.x/.y/.z` for vectors and the original field name for scalars.
    pub(super) fn components(&self) -> [NamedComponent; ACTIVE_COMPONENT_COUNT] {
        std::array::from_fn(|component| {
            let mut remaining = component;
            for (slot, field) in OUTPUT_FIELDS.iter().enumerate() {
                if remaining < field.active_lanes {
                    return NamedComponent {
                        name: COMPONENT_NAMES[component],
                        value: self.lanes[slot][remaining],
                    };
                }
                remaining -= field.active_lanes;
            }
            unreachable!("static output layout has exactly 34 active components")
        })
    }
}

/// Require an exact count*320-byte readback with finite words and canonical
/// zero padding. Validate the entire buffer before allocating retained outputs.
/// Active signed zero is valid; reserved negative zero has nonzero bits and fails.
pub(super) fn decode_readback(
    header: ProbeHeader,
    bytes: &[u8],
) -> Result<Vec<OutputCase>, ProbeError> {
    let expected = checked_bytes(header.count(), OUTPUT_CASE_BYTES, MAX_READBACK_BYTES)?;
    if bytes.len() != expected {
        return Err(ProbeError::ReadbackLength {
            expected,
            actual: bytes.len(),
        });
    }
    // The exact-length check above guarantees no remainder.
    let (blocks, _) = bytes.as_chunks::<OUTPUT_CASE_BYTES>();
    for (case, block) in blocks.iter().enumerate() {
        for (slot, field) in OUTPUT_FIELDS.iter().enumerate() {
            for lane in 0..4 {
                let bits = read_word(block, slot * 16 + lane * 4);
                if !f32::from_bits(bits).is_finite() {
                    return Err(ProbeError::NonFiniteReadback {
                        case,
                        field: field.name,
                        lane,
                    });
                }
                if lane >= field.active_lanes && bits != 0 {
                    return Err(ProbeError::NonZeroPadding {
                        case,
                        field: field.name,
                        lane,
                        bits,
                    });
                }
            }
        }
    }
    let mut outputs = Vec::new();
    outputs
        .try_reserve_exact(header.count())
        .map_err(|_| ProbeError::AllocationFailed)?;
    for block in blocks {
        let lanes = std::array::from_fn(|slot| {
            std::array::from_fn(|lane| f32::from_bits(read_word(block, slot * 16 + lane * 4)))
        });
        outputs.push(OutputCase { lanes });
    }
    Ok(outputs)
}

fn read_word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("validated wire word"),
    )
}
