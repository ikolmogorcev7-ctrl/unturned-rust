//! Prepare one native XYZ translation-offset or scale-multiplier track.
//!
//! Keys are expressed in native local-transform units. Translation offsets
//! are added to the rest translation in parent space. Scale multipliers
//! apply componentwise to the signed rest scale.

use std::fmt;

pub use crate::rotation_keys::{DerivativeSide, Playback};

// Per-track limits from NATIVE_JOINT_CLIP_V1 and NATIVE_SCALAR_HERMITE_V1.
const MAX_DURATION_TICKS: u32 = 60_000;
const MAX_KEYS: usize = 1024;
const MAX_COMPONENT: f32 = 1_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VectorKey {
    pub time_ticks: f32,
    pub value: [f32; 3],
    /// Incoming XYZ derivative per tick.
    pub incoming: [f32; 3],
    /// Outgoing XYZ derivative per tick.
    pub outgoing: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorMode {
    TranslationOffset,
    ScaleMultiplier,
}

impl VectorMode {
    pub fn neutral_value(self) -> [f32; 3] {
        match self {
            Self::TranslationOffset => [0.0; 3],
            Self::ScaleMultiplier => [1.0; 3],
        }
    }
}

/// Immutable prepared keys, owned independently of the input slice.
#[derive(Debug)]
pub struct PreparedVectorKeys {
    duration_ticks: u32,
    playback: Playback,
    mode: VectorMode,
    keys: Vec<VectorKey>,
}

impl PreparedVectorKeys {
    pub fn keys(&self) -> &[VectorKey] {
        &self.keys
    }

    pub fn duration_ticks(&self) -> u32 {
        self.duration_ticks
    }

    pub fn playback(&self) -> Playback {
        self.playback
    }

    pub fn mode(&self) -> VectorMode {
        self.mode
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum VectorKeyError {
    Duration {
        ticks: u32,
    },
    KeyCount {
        received: usize,
    },
    NonFiniteTime {
        key: usize,
    },
    TimeNotIncreasing {
        key: usize,
    },
    StartTime,
    EndTime,
    NonFiniteValue {
        key: usize,
        component: usize,
    },
    ValueLimit {
        key: usize,
        component: usize,
    },
    NonPositiveScale {
        key: usize,
        component: usize,
    },
    NonFiniteDerivative {
        key: usize,
        side: DerivativeSide,
        component: usize,
    },
    DerivativeLimit {
        key: usize,
        side: DerivativeSide,
        component: usize,
    },
    OpenLoop,
    AllocationFailed,
}

impl fmt::Display for VectorKeyError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duration { ticks } => write!(
                out,
                "vector duration {ticks} is outside 1..={MAX_DURATION_TICKS} ticks"
            ),
            Self::KeyCount { received } => write!(
                out,
                "expected 2..={MAX_KEYS} vector keys, received {received}"
            ),
            Self::NonFiniteTime { key } => write!(out, "non-finite time at vector key {key}"),
            Self::TimeNotIncreasing { key } => {
                write!(out, "time does not increase at vector key {key}")
            }
            Self::StartTime => out.write_str("first vector key must be at tick zero"),
            Self::EndTime => out.write_str("last vector key must be at the exact duration"),
            Self::NonFiniteValue { key, component } => write!(
                out,
                "non-finite value at vector key {key}, XYZ component {component}"
            ),
            Self::ValueLimit { key, component } => write!(
                out,
                "value at vector key {key}, XYZ component {component} exceeds {MAX_COMPONENT} in magnitude"
            ),
            Self::NonPositiveScale { key, component } => write!(
                out,
                "scale multiplier at vector key {key}, XYZ component {component} must be positive"
            ),
            Self::NonFiniteDerivative {
                key,
                side,
                component,
            } => write!(
                out,
                "non-finite {side:?} derivative at vector key {key}, XYZ component {component}"
            ),
            Self::DerivativeLimit {
                key,
                side,
                component,
            } => write!(
                out,
                "{side:?} derivative at vector key {key}, XYZ component {component} exceeds {MAX_COMPONENT} per tick"
            ),
            Self::OpenLoop => out.write_str("vector loop endpoint values differ"),
            Self::AllocationFailed => {
                out.write_str("unable to reserve vector keys within the capacity limit")
            }
        }
    }
}

impl std::error::Error for VectorKeyError {}

/// Validate the whole track before reserving output, then copy keys in input
/// order with their original bits. Scale positivity is checked at the keys.
/// The caller evaluates and validates scale between keys.
pub fn prepare(
    duration_ticks: u32,
    playback: Playback,
    mode: VectorMode,
    keys: &[VectorKey],
) -> Result<PreparedVectorKeys, VectorKeyError> {
    validate(duration_ticks, playback, mode, keys)?;

    // The count limit bounds both the request and retained capacity to
    // MAX_KEYS * size_of::<VectorKey>() (40 KiB of key storage).
    let mut prepared = Vec::new();
    prepared
        .try_reserve_exact(keys.len())
        .map_err(|_| VectorKeyError::AllocationFailed)?;
    if prepared.capacity() > MAX_KEYS {
        return Err(VectorKeyError::AllocationFailed);
    }
    prepared.extend_from_slice(keys);

    Ok(PreparedVectorKeys {
        duration_ticks,
        playback,
        mode,
        keys: prepared,
    })
}

fn validate(
    duration_ticks: u32,
    playback: Playback,
    mode: VectorMode,
    keys: &[VectorKey],
) -> Result<(), VectorKeyError> {
    if !(1..=MAX_DURATION_TICKS).contains(&duration_ticks) {
        return Err(VectorKeyError::Duration {
            ticks: duration_ticks,
        });
    }
    if !(2..=MAX_KEYS).contains(&keys.len()) {
        return Err(VectorKeyError::KeyCount {
            received: keys.len(),
        });
    }

    for (index, key) in keys.iter().enumerate() {
        if !key.time_ticks.is_finite() {
            return Err(VectorKeyError::NonFiniteTime { key: index });
        }
        if index > 0 && key.time_ticks <= keys[index - 1].time_ticks {
            return Err(VectorKeyError::TimeNotIncreasing { key: index });
        }
        for (component, value) in key.value.into_iter().enumerate() {
            if !value.is_finite() {
                return Err(VectorKeyError::NonFiniteValue {
                    key: index,
                    component,
                });
            }
            if value.abs() > MAX_COMPONENT {
                return Err(VectorKeyError::ValueLimit {
                    key: index,
                    component,
                });
            }
            if mode == VectorMode::ScaleMultiplier && value <= 0.0 {
                return Err(VectorKeyError::NonPositiveScale {
                    key: index,
                    component,
                });
            }
        }
        validate_derivative(index, DerivativeSide::Incoming, key.incoming)?;
        validate_derivative(index, DerivativeSide::Outgoing, key.outgoing)?;
    }

    let first = &keys[0];
    let last = &keys[keys.len() - 1];
    if first.time_ticks != 0.0 {
        return Err(VectorKeyError::StartTime);
    }
    if last.time_ticks != duration_ticks as f32 {
        return Err(VectorKeyError::EndTime);
    }
    if playback == Playback::Loop && first.value != last.value {
        return Err(VectorKeyError::OpenLoop);
    }
    Ok(())
}

fn validate_derivative(
    key: usize,
    side: DerivativeSide,
    derivative: [f32; 3],
) -> Result<(), VectorKeyError> {
    for (component, value) in derivative.into_iter().enumerate() {
        if !value.is_finite() {
            return Err(VectorKeyError::NonFiniteDerivative {
                key,
                side,
                component,
            });
        }
        if value.abs() > MAX_COMPONENT {
            return Err(VectorKeyError::DerivativeLimit {
                key,
                side,
                component,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
