//! Prepare one native XYZW rotation track from caller-owned keys.
//!
//! Hemisphere alignment is an optional representation change. It keeps both
//! derivatives attached to the signed value, and does not evaluate a curve.

use std::fmt;

const MAX_DURATION_TICKS: u32 = 60_000;
const MAX_KEYS: usize = 1024;
// Match the position cache's admission tolerance on the squared unit norm.
const UNIT_NORM_SQUARED_TOLERANCE: f64 = 1.0e-4;
// Tolerance on the absolute cosine of the angle in normalized XYZW space.
const LOOP_COSINE_TOLERANCE: f64 = 1.0e-8;
// The native scalar track component envelope, applied here per tick.
const MAX_DERIVATIVE: f32 = 1_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RotationKey {
    pub time_ticks: f32,
    pub value: [f32; 4],
    /// Incoming XYZW derivative per tick.
    pub incoming: [f32; 4],
    /// Outgoing XYZW derivative per tick.
    pub outgoing: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Playback {
    Once,
    Loop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignMode {
    Preserve,
    /// Choose consistent hemispheres for adjacent keys. A zero dot product
    /// keeps the input sign, and the first key sets the starting hemisphere.
    ShortestArc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DerivativeSide {
    Incoming,
    Outgoing,
}

/// Immutable prepared keys, owned independently of the input slice.
#[derive(Debug)]
pub struct PreparedRotationKeys {
    duration_ticks: u32,
    playback: Playback,
    sign_mode: SignMode,
    keys: Vec<RotationKey>,
}

impl PreparedRotationKeys {
    pub fn keys(&self) -> &[RotationKey] {
        &self.keys
    }

    pub fn duration_ticks(&self) -> u32 {
        self.duration_ticks
    }

    pub fn playback(&self) -> Playback {
        self.playback
    }

    pub fn sign_mode(&self) -> SignMode {
        self.sign_mode
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RotationKeyError {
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
    NonUnitValue {
        key: usize,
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

impl fmt::Display for RotationKeyError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duration { ticks } => write!(
                out,
                "rotation duration {ticks} is outside 1..={MAX_DURATION_TICKS} ticks"
            ),
            Self::KeyCount { received } => write!(
                out,
                "expected 2..={MAX_KEYS} rotation keys, received {received}"
            ),
            Self::NonFiniteTime { key } => write!(out, "non-finite time at rotation key {key}"),
            Self::TimeNotIncreasing { key } => {
                write!(out, "time does not increase at rotation key {key}")
            }
            Self::StartTime => out.write_str("first rotation key must be at tick zero"),
            Self::EndTime => out.write_str("last rotation key must be at the exact duration"),
            Self::NonFiniteValue { key, component } => write!(
                out,
                "non-finite rotation value at key {key}, XYZW component {component}"
            ),
            Self::NonUnitValue { key } => {
                write!(out, "rotation value at key {key} is not unit length")
            }
            Self::NonFiniteDerivative {
                key,
                side,
                component,
            } => write!(
                out,
                "non-finite {side:?} derivative at rotation key {key}, XYZW component {component}"
            ),
            Self::DerivativeLimit {
                key,
                side,
                component,
            } => write!(
                out,
                "{side:?} derivative at rotation key {key}, XYZW component {component} exceeds {MAX_DERIVATIVE} per tick"
            ),
            Self::OpenLoop => out.write_str("rotation loop endpoint orientations differ"),
            Self::AllocationFailed => out.write_str("unable to reserve prepared rotation keys"),
        }
    }
}

impl std::error::Error for RotationKeyError {}

/// Validate the whole track before allocating output. Keep all original bits
/// except for the value and derivatives of keys flipped in shortest-arc mode.
pub fn prepare(
    duration_ticks: u32,
    playback: Playback,
    sign_mode: SignMode,
    keys: &[RotationKey],
) -> Result<PreparedRotationKeys, RotationKeyError> {
    validate(duration_ticks, playback, keys)?;

    let mut prepared = Vec::new();
    prepared
        .try_reserve_exact(keys.len())
        .map_err(|_| RotationKeyError::AllocationFailed)?;
    match sign_mode {
        SignMode::Preserve => prepared.extend_from_slice(keys),
        SignMode::ShortestArc => {
            prepared.push(keys[0]);
            let mut previous = keys[0].value;
            for &key in &keys[1..] {
                let mut key = key;
                if dot(previous, key.value) < 0.0 {
                    key.value = key.value.map(|component| -component);
                    key.incoming = key.incoming.map(|component| -component);
                    key.outgoing = key.outgoing.map(|component| -component);
                }
                previous = key.value;
                prepared.push(key);
            }
        }
    }

    Ok(PreparedRotationKeys {
        duration_ticks,
        playback,
        sign_mode,
        keys: prepared,
    })
}

fn validate(
    duration_ticks: u32,
    playback: Playback,
    keys: &[RotationKey],
) -> Result<(), RotationKeyError> {
    if !(1..=MAX_DURATION_TICKS).contains(&duration_ticks) {
        return Err(RotationKeyError::Duration {
            ticks: duration_ticks,
        });
    }
    if !(2..=MAX_KEYS).contains(&keys.len()) {
        return Err(RotationKeyError::KeyCount {
            received: keys.len(),
        });
    }

    for (index, key) in keys.iter().enumerate() {
        if !key.time_ticks.is_finite() {
            return Err(RotationKeyError::NonFiniteTime { key: index });
        }
        if index > 0 && key.time_ticks <= keys[index - 1].time_ticks {
            return Err(RotationKeyError::TimeNotIncreasing { key: index });
        }
        if let Some(component) = key.value.iter().position(|value| !value.is_finite()) {
            return Err(RotationKeyError::NonFiniteValue {
                key: index,
                component,
            });
        }
        if (dot(key.value, key.value) - 1.0).abs() > UNIT_NORM_SQUARED_TOLERANCE {
            return Err(RotationKeyError::NonUnitValue { key: index });
        }
        validate_derivative(index, DerivativeSide::Incoming, key.incoming)?;
        validate_derivative(index, DerivativeSide::Outgoing, key.outgoing)?;
    }

    let first = keys[0];
    let last = keys[keys.len() - 1];
    if first.time_ticks != 0.0 {
        return Err(RotationKeyError::StartTime);
    }
    if last.time_ticks != duration_ticks as f32 {
        return Err(RotationKeyError::EndTime);
    }
    if playback == Playback::Loop {
        let norms = (dot(first.value, first.value) * dot(last.value, last.value)).sqrt();
        let cosine = dot(first.value, last.value).abs() / norms;
        if cosine < 1.0 - LOOP_COSINE_TOLERANCE {
            return Err(RotationKeyError::OpenLoop);
        }
    }
    Ok(())
}

fn validate_derivative(
    key: usize,
    side: DerivativeSide,
    derivative: [f32; 4],
) -> Result<(), RotationKeyError> {
    for (component, value) in derivative.into_iter().enumerate() {
        if !value.is_finite() {
            return Err(RotationKeyError::NonFiniteDerivative {
                key,
                side,
                component,
            });
        }
        if value.abs() > MAX_DERIVATIVE {
            return Err(RotationKeyError::DerivativeLimit {
                key,
                side,
                component,
            });
        }
    }
    Ok(())
}

fn dot(left: [f32; 4], right: [f32; 4]) -> f64 {
    left.into_iter()
        .zip(right)
        .map(|(a, b)| f64::from(a) * f64::from(b))
        .sum()
}

#[cfg(test)]
mod tests;
