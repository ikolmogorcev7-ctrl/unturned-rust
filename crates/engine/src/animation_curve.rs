//! Bounded native finite scalar Hermite curves.
//!
//! Derivatives are value per time unit. This module does not interpret source
//! tangent/weight modes, wrap/extrapolation, clips, transforms or Unity curves.
use std::{fmt, mem};

const MAX_KEYS: usize = 1024;
const MAX_KEY_ALLOCATION_BYTES: usize = 16 * 1024;
const MAX_COMPONENT: f32 = 1_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScalarHermiteKey {
    pub time: f32,
    pub value: f32,
    pub in_derivative: f32,
    pub out_derivative: f32,
}
const _: [(); 16] = [(); mem::size_of::<ScalarHermiteKey>()];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveField {
    Time,
    Value,
    InDerivative,
    OutDerivative,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveError {
    Empty,
    TooManyKeys,
    NonFiniteKey { index: usize, field: CurveField },
    OutOfBounds { index: usize, field: CurveField },
    NonIncreasingTime { index: usize },
    Allocation,
    Capacity,
    NonFiniteSampleTime,
    OutOfRange,
    NonFiniteResult,
}
impl fmt::Display for CurveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("scalar Hermite curve needs at least one key"),
            Self::TooManyKeys => f.write_str("scalar Hermite curve exceeds 1024 keys"),
            Self::NonFiniteKey { index, field } => {
                write!(f, "scalar Hermite key {index} {field:?} is nonfinite")
            }
            Self::OutOfBounds { index, field } => write!(
                f,
                "scalar Hermite key {index} {field:?} exceeds abs 1000000"
            ),
            Self::NonIncreasingTime { index } => {
                write!(f, "scalar Hermite key {index} time must strictly increase")
            }
            Self::Allocation => f.write_str("scalar Hermite key allocation failed"),
            Self::Capacity => f.write_str("scalar Hermite retained key capacity exceeds 16 KiB"),
            Self::NonFiniteSampleTime => f.write_str("scalar Hermite sample time is nonfinite"),
            Self::OutOfRange => {
                f.write_str("scalar Hermite sample time is outside the closed key range")
            }
            Self::NonFiniteResult => {
                f.write_str("scalar Hermite result is not finite and representable as f32")
            }
        }
    }
}
impl std::error::Error for CurveError {}

/// One immutable retained key allocation; no automatic deep Clone or interval
/// storage. Construction validates every input before allocation or copying.
#[derive(Debug)]
pub struct ScalarHermiteCurve {
    keys: Vec<ScalarHermiteKey>,
}

impl ScalarHermiteCurve {
    pub fn try_new(keys: &[ScalarHermiteKey]) -> Result<Self, CurveError> {
        #[cfg(test)]
        {
            Self::construct(
                keys,
                ConstructionFault::None,
                &mut ConstructionProbe::default(),
            )
        }
        #[cfg(not(test))]
        {
            Self::construct(keys)
        }
    }

    fn construct(
        keys: &[ScalarHermiteKey],
        #[cfg(test)] fault: ConstructionFault,
        #[cfg(test)] probe: &mut ConstructionProbe,
    ) -> Result<Self, CurveError> {
        #[cfg(test)]
        {
            *probe = ConstructionProbe::default();
        }
        if keys.is_empty() {
            return Err(CurveError::Empty);
        }
        if keys.len() > MAX_KEYS {
            return Err(CurveError::TooManyKeys);
        }
        // Deterministic precedence: source index, Time/Value/In/Out, then this
        // index's relation to its predecessor. Never sort or merge authored data.
        for (index, key) in keys.iter().enumerate() {
            for (field, value) in [
                (CurveField::Time, key.time),
                (CurveField::Value, key.value),
                (CurveField::InDerivative, key.in_derivative),
                (CurveField::OutDerivative, key.out_derivative),
            ] {
                if !value.is_finite() {
                    return Err(CurveError::NonFiniteKey { index, field });
                }
                if value.abs() > MAX_COMPONENT {
                    return Err(CurveError::OutOfBounds { index, field });
                }
            }
            if index != 0 {
                let dt = f64::from(key.time) - f64::from(keys[index - 1].time);
                if !dt.is_finite() || dt <= 0.0 {
                    return Err(CurveError::NonIncreasingTime { index });
                }
            }
            #[cfg(test)]
            {
                probe.validated_keys += 1;
            }
        }
        let requested_bytes = keys
            .len()
            .checked_mul(mem::size_of::<ScalarHermiteKey>())
            .ok_or(CurveError::Capacity)?;
        if requested_bytes > MAX_KEY_ALLOCATION_BYTES {
            return Err(CurveError::Capacity);
        }
        #[cfg(test)]
        {
            probe.preflight_bytes = requested_bytes;
            probe.preflight_passed = true;
        }

        let mut owned = Vec::new();
        #[cfg(test)]
        {
            probe.reserve_attempts += 1;
        }
        #[cfg(test)]
        if fault == ConstructionFault::ReserveFailure {
            // Explicit per-call controlled refusal; no allocator OOM is claimed.
            return Err(CurveError::Allocation);
        }
        let reserve_count = keys.len();
        #[cfg(test)]
        let reserve_count = if fault == ConstructionFault::OverreserveOneKey {
            // Exercise the real Vec and unchanged post-reserve 16-KiB guard
            // with at most 1025 keys (16400 bytes), never a huge allocation.
            reserve_count.checked_add(1).ok_or(CurveError::Capacity)?
        } else {
            reserve_count
        };
        #[cfg(test)]
        {
            probe.reserve_calls += 1;
        }
        owned
            .try_reserve_exact(reserve_count)
            .map_err(|_| CurveError::Allocation)?;
        let actual_capacity = owned.capacity();
        #[cfg(test)]
        {
            probe.actual_capacity = actual_capacity;
            probe.capacity_checked = true;
        }
        let actual_bytes = actual_capacity
            .checked_mul(mem::size_of::<ScalarHermiteKey>())
            .ok_or(CurveError::Capacity)?;
        #[cfg(test)]
        {
            probe.actual_capacity_bytes = actual_bytes;
        }
        if actual_capacity < keys.len() || actual_bytes > MAX_KEY_ALLOCATION_BYTES {
            return Err(CurveError::Capacity);
        }
        // Capacity was already checked; these pushes cannot grow the allocation.
        for key in keys {
            owned.push(*key);
            #[cfg(test)]
            {
                probe.copied_keys += 1;
            }
        }
        Ok(Self { keys: owned })
    }

    pub fn keys(&self) -> &[ScalarHermiteKey] {
        &self.keys
    }

    pub fn sample(&self, time: f32) -> Result<f32, CurveError> {
        #[cfg(test)]
        {
            self.sample_internal(time, &mut SampleProbe::default())
        }
        #[cfg(not(test))]
        {
            self.sample_internal(time)
        }
    }

    fn sample_internal(
        &self,
        time: f32,
        #[cfg(test)] probe: &mut SampleProbe,
    ) -> Result<f32, CurveError> {
        #[cfg(test)]
        {
            *probe = SampleProbe::default();
        }
        if !time.is_finite() {
            return Err(CurveError::NonFiniteSampleTime);
        }
        let last = self.keys.len() - 1;
        if time < self.keys[0].time || time > self.keys[last].time {
            return Err(CurveError::OutOfRange);
        }
        for index in [0, last] {
            if time == self.keys[index].time {
                #[cfg(test)]
                {
                    probe.exact_knot = Some(index);
                }
                return Ok(self.keys[index].value);
            }
        }

        // Lower bound, at most 11 actual loop iterations for at most 1024 keys.
        let mut low = 0;
        let mut high = self.keys.len();
        while low < high {
            #[cfg(test)]
            {
                probe.search_iterations += 1;
            }
            let middle = low + (high - low) / 2;
            if self.keys[middle].time < time {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        if time == self.keys[low].time {
            #[cfg(test)]
            {
                probe.exact_knot = Some(low);
            }
            return Ok(self.keys[low].value);
        }
        let left = self.keys[low - 1];
        let right = self.keys[low];
        #[cfg(test)]
        {
            probe.bracket = Some([low - 1, low]);
        }

        // Fixed f64 arithmetic, written association from the native contract.
        // Derivatives have value/time units; multiply each by f64 dt first.
        let dt = f64::from(right.time) - f64::from(left.time);
        let s = (f64::from(time) - f64::from(left.time)) / dt;
        let s2 = s * s;
        let s3 = s2 * s;
        let h00 = (2.0 * s3 - 3.0 * s2) + 1.0;
        let h10 = (s3 - 2.0 * s2) + s;
        let h01 = (-2.0 * s3) + 3.0 * s2;
        let h11 = s3 - s2;
        let left_derivative = dt * f64::from(left.out_derivative);
        let right_derivative = dt * f64::from(right.in_derivative);
        let a = h00 * f64::from(left.value);
        let b = h10 * left_derivative;
        let c = h01 * f64::from(right.value);
        let d = h11 * right_derivative;
        let y = ((a + b) + c) + d;
        if !y.is_finite() || y < f64::from(f32::MIN) || y > f64::from(f32::MAX) {
            return Err(CurveError::NonFiniteResult);
        }
        // Exactly one conversion of a non-knot result. Small finite results may
        // round to subnormal/signed zero; no extra minimum magnitude is imposed.
        let value = y as f32;
        if !value.is_finite() {
            return Err(CurveError::NonFiniteResult);
        }
        Ok(value)
    }

    #[cfg(test)]
    fn try_new_with_probe(
        keys: &[ScalarHermiteKey],
        fault: ConstructionFault,
        probe: &mut ConstructionProbe,
    ) -> Result<Self, CurveError> {
        Self::construct(keys, fault, probe)
    }
    #[cfg(test)]
    fn sample_with_probe(&self, time: f32, probe: &mut SampleProbe) -> Result<f32, CurveError> {
        self.sample_internal(time, probe)
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConstructionFault {
    None,
    ReserveFailure,
    OverreserveOneKey,
}
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
struct ConstructionProbe {
    validated_keys: usize,
    preflight_bytes: usize,
    preflight_passed: bool,
    reserve_attempts: usize,
    reserve_calls: usize,
    copied_keys: usize,
    actual_capacity: usize,
    actual_capacity_bytes: usize,
    capacity_checked: bool,
}
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
struct SampleProbe {
    search_iterations: usize,
    exact_knot: Option<usize>,
    bracket: Option<[usize; 2]>,
}

#[cfg(test)]
mod tests;
