//! Arithmetic-only guard for the published unity-rs-core 0.6.3 Mesh layout.
//! mesh.rs::read_packed_float reads u32 NumItems, f32 Range/Start, i32 Data
//! length, payload, align4, u8 BitSize, align4. PackedInt omits Range/Start.
//! packed_bits.rs::unpack allocates NumItems values and reads BitSize bits per
//! value. No private upstream fields, payload reads, allocation or unpack occur
//! here. The parent must use the SAME immutable object bytes for preflight and
//! the later decoder and retain the existing exact-object hash/size pins.
use serde::Serialize;

const MAX_ITEMS: u64 = 200_000;
const MAX_SOURCE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_EXPANDED_BYTES: u64 = 8 * 1024 * 1024;
const MAX_WORK: u64 = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PackedError {
    Budget(String),
    Invalid(String),
    Unsupported(String),
}
impl std::fmt::Display for PackedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Budget(message) | Self::Invalid(message) | Self::Unsupported(message) => {
                f.write_str(message)
            }
        }
    }
}
impl std::error::Error for PackedError {}

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct PackedLimits {
    /// Aggregate raw scalar items across all ten CompressedMesh packets.
    pub maximum_items: u64,
    /// Aggregate declared packed payload bytes; object size has the same hard
    /// upper bound but is checked independently by the parent raw reader.
    pub maximum_source_bytes: u64,
    /// Four bytes per raw f32/u32 scalar, not reconstructed XYZ/skin buffers.
    pub maximum_expanded_bytes: u64,
    /// Conservative bit-reader operations: max(1,NumItems)*max(1,BitSize).
    pub maximum_work_units: u64,
}
impl Default for PackedLimits {
    fn default() -> Self {
        Self {
            maximum_items: MAX_ITEMS,
            maximum_source_bytes: MAX_SOURCE_BYTES,
            maximum_expanded_bytes: MAX_EXPANDED_BYTES,
            maximum_work_units: MAX_WORK,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(super) struct PackedUsage {
    pub items: u64,
    pub source_bytes: u64,
    pub expanded_bytes: u64,
    pub work_units: u64,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PackedMeta {
    pub item_count: u64,
    pub data_bytes: u64,
    pub bit_size: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(super) struct PackedSpan {
    pub data_end: u64,
    pub bit_size_offset: u64,
    pub end_offset: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(super) struct PackedPlan {
    pub item_count: u64,
    pub data_bytes: u64,
    pub bit_size: u8,
    pub required_data_bytes: u64,
    pub expanded_bytes: u64,
    pub work_units: u64,
    pub float_range_bits: Option<u32>,
    pub float_start_bits: Option<u32>,
}

pub(super) struct PackedBudget {
    limits: PackedLimits,
    usage: PackedUsage,
}
impl PackedBudget {
    pub fn new(limits: PackedLimits) -> Result<Self, PackedError> {
        for (limit, hard) in [
            (limits.maximum_items, MAX_ITEMS),
            (limits.maximum_source_bytes, MAX_SOURCE_BYTES),
            (limits.maximum_expanded_bytes, MAX_EXPANDED_BYTES),
            (limits.maximum_work_units, MAX_WORK),
        ] {
            if limit == 0 || limit > hard {
                return Err(PackedError::Budget(
                    "Invalid/excessive raw packed Mesh limits".into(),
                ));
            }
        }
        Ok(Self {
            limits,
            usage: PackedUsage::default(),
        })
    }

    pub fn usage(&self) -> PackedUsage {
        self.usage
    }

    /// Call immediately after NumItems and declared Data length, BEFORE
    /// seeking/skipping or reading any payload or the trailing BitSize byte.
    /// Offsets are relative to the beginning of this immutable Mesh object.
    /// This does not commit totals: the caller finishes one packet and calls
    /// validate_int/float before beginning the next packet.
    pub fn preflight_payload(
        &self,
        item_count: u64,
        data_bytes: u64,
        data_offset: u64,
        object_bytes: u64,
    ) -> Result<PackedSpan, PackedError> {
        // Item/expanded/minimum work caps must precede offset arithmetic too:
        // tiny or empty storage cannot conceal a massive NumItems allocation.
        self.next_usage(item_count, data_bytes, 1)?;
        if object_bytes > MAX_SOURCE_BYTES {
            return Err(PackedError::Budget(
                "Raw packed Mesh object exceeds4MiB before payload access".into(),
            ));
        }
        let data_end = data_offset.checked_add(data_bytes).ok_or_else(|| {
            PackedError::Invalid("Raw packed Mesh payload end overflow before seek".into())
        })?;
        let bit_size_offset = aligned4(data_end)?;
        let end_offset = aligned4(bit_size_offset.checked_add(1).ok_or_else(|| {
            PackedError::Invalid("Raw packed Mesh BitSize end overflow before seek".into())
        })?)?;
        if data_offset > object_bytes || data_end > object_bytes || end_offset > object_bytes {
            return Err(PackedError::Invalid(
                "Truncated raw packed Mesh payload/BitSize/alignment before seek".into(),
            ));
        }
        Ok(PackedSpan {
            data_end,
            bit_size_offset,
            end_offset,
        })
    }

    pub fn validate_int(&mut self, meta: PackedMeta) -> Result<PackedPlan, PackedError> {
        self.validate(meta, None)
    }

    pub fn validate_float(
        &mut self,
        meta: PackedMeta,
        range: f32,
        start: f32,
    ) -> Result<PackedPlan, PackedError> {
        // First apply the metadata size caps even to a zero-width vector.
        self.next_usage(meta.item_count, meta.data_bytes, 1)?;
        if !range.is_finite() || !start.is_finite() {
            return Err(PackedError::Invalid(
                "Non-finite raw packed Mesh Range/Start; no repair inferred".into(),
            ));
        }
        self.validate(meta, Some((range.to_bits(), start.to_bits())))
    }

    fn validate(
        &mut self,
        meta: PackedMeta,
        float: Option<(u32, u32)>,
    ) -> Result<PackedPlan, PackedError> {
        let next = self.next_usage(
            meta.item_count,
            meta.data_bytes,
            u64::from(meta.bit_size.max(1)),
        )?;
        if meta.bit_size > 32 {
            return Err(PackedError::Unsupported(
                "Raw packed Mesh BitSize exceeds audited32bits before unpack".into(),
            ));
        }
        if meta.item_count != 0 && meta.bit_size == 0 {
            return Err(PackedError::Invalid(
                "Nonempty raw packed Mesh zero BitSize before unpack".into(),
            ));
        }
        let required_data_bytes = required_storage(meta.item_count, meta.bit_size)?;
        if required_data_bytes > meta.data_bytes {
            return Err(PackedError::Invalid(
                "Truncated raw packed Mesh bits: NumItems*BitSize exceeds Data bytes".into(),
            ));
        }
        // Extra source storage is retained and charged, never silently trimmed.
        // Unity may include padding; only its lower required bound is asserted.
        let plan = PackedPlan {
            item_count: meta.item_count,
            data_bytes: meta.data_bytes,
            bit_size: meta.bit_size,
            required_data_bytes,
            expanded_bytes: meta
                .item_count
                .checked_mul(4)
                .ok_or_else(|| PackedError::Invalid("Raw packed Mesh expansion overflow".into()))?,
            work_units: meta
                .item_count
                .max(1)
                .checked_mul(u64::from(meta.bit_size.max(1)))
                .ok_or_else(|| PackedError::Invalid("Raw packed Mesh work overflow".into()))?,
            float_range_bits: float.map(|v| v.0),
            float_start_bits: float.map(|v| v.1),
        };
        // A malformed/rejected packet consumes no allowance for later packets;
        // the parent aborts that Mesh before any decoder callback is possible.
        self.usage = next;
        Ok(plan)
    }

    fn next_usage(
        &self,
        items: u64,
        bytes: u64,
        bit_work: u64,
    ) -> Result<PackedUsage, PackedError> {
        // Counts and checked products are validated before data availability.
        let item_total = capped_add(
            self.usage.items,
            items,
            self.limits.maximum_items,
            "NumItems",
        )?;
        let expanded = items
            .checked_mul(4)
            .ok_or_else(|| PackedError::Invalid("Raw packed Mesh expansion overflow".into()))?;
        let expanded_total = capped_add(
            self.usage.expanded_bytes,
            expanded,
            self.limits.maximum_expanded_bytes,
            "expanded bytes",
        )?;
        let source_total = capped_add(
            self.usage.source_bytes,
            bytes,
            self.limits.maximum_source_bytes,
            "payload bytes",
        )?;
        let work = items
            .max(1)
            .checked_mul(bit_work)
            .ok_or_else(|| PackedError::Invalid("Raw packed Mesh work overflow".into()))?;
        let work_total = capped_add(
            self.usage.work_units,
            work,
            self.limits.maximum_work_units,
            "work",
        )?;
        Ok(PackedUsage {
            items: item_total,
            source_bytes: source_total,
            expanded_bytes: expanded_total,
            work_units: work_total,
        })
    }
}

fn capped_add(used: u64, next: u64, cap: u64, label: &str) -> Result<u64, PackedError> {
    used.checked_add(next).filter(|n| *n <= cap).ok_or_else(|| {
        PackedError::Budget(format!(
            "Raw packed Mesh aggregate {label} cap/overflow before allocation"
        ))
    })
}
fn aligned4(offset: u64) -> Result<u64, PackedError> {
    offset.checked_add(3).map(|v| v & !3).ok_or_else(|| {
        PackedError::Invalid("Raw packed Mesh alignment overflow before seek".into())
    })
}
fn required_storage(items: u64, bits: u8) -> Result<u64, PackedError> {
    items
        .checked_mul(u64::from(bits))
        .and_then(|v| v.checked_add(7))
        .map(|v| v / 8)
        .ok_or_else(|| PackedError::Invalid("Raw packed Mesh required bit storage overflow".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> PackedBudget {
        PackedBudget::new(PackedLimits::default()).unwrap()
    }
    fn meta(items: u64, bytes: u64, bits: u8) -> PackedMeta {
        PackedMeta {
            item_count: items,
            data_bytes: bytes,
            bit_size: bits,
        }
    }

    #[test]
    fn metadata_storage_rounds_up_bits_and_keeps_extra_declared_bytes() {
        let mut b = budget();
        let plan = b.validate_int(meta(3, 3, 3)).unwrap();
        assert_eq!(plan.required_data_bytes, 2);
        assert_eq!(plan.data_bytes, 3);
        assert_eq!(plan.expanded_bytes, 12);
        assert_eq!(plan.work_units, 9);
        assert_eq!(b.usage().source_bytes, 3);
    }

    #[test]
    fn packed_float_keeps_original_scalar_bits_without_unpacking() {
        let mut b = budget();
        let plan = b.validate_float(meta(2, 2, 8), 2.5, -1.0).unwrap();
        assert_eq!(plan.float_range_bits, Some(2.5_f32.to_bits()));
        assert_eq!(plan.float_start_bits, Some((-1.0_f32).to_bits()));
        assert_eq!(plan.required_data_bytes, 2);
        assert!(b.validate_float(meta(0, 0, 0), f32::NAN, 0.0).is_err());
        assert!(b.validate_float(meta(0, 0, 0), 1.0, f32::INFINITY).is_err());
    }

    #[test]
    fn huge_zero_bit_count_is_rejected_by_count_before_unpack_or_payload_seek() {
        let b = budget();
        let error = b
            .preflight_payload(u64::from(u32::MAX), 0, 16, 24)
            .unwrap_err();
        assert!(matches!(error,PackedError::Budget(message) if message.contains("NumItems")));
        let mut b = budget();
        assert!(matches!(
            b.validate_int(meta(u64::from(u32::MAX), 0, 0)),
            Err(PackedError::Budget(_))
        ));
        assert!(b.validate_float(meta(u64::MAX, 0, 0), 0.0, 0.0).is_err());
    }

    #[test]
    fn nonempty_zero_width_and_width_over32_never_authorize_unpack() {
        let mut b = budget();
        assert!(matches!(
            b.validate_int(meta(1, 0, 0)),
            Err(PackedError::Invalid(_))
        ));
        assert!(b.validate_float(meta(1, 0, 0), 0.0, 0.0).is_err());
        assert!(matches!(
            b.validate_int(meta(1, 8, 33)),
            Err(PackedError::Unsupported(_))
        ));
        assert!(b.validate_float(meta(1, 32, 255), 1.0, 0.0).is_err());
        assert_eq!(b.usage(), PackedUsage::default());
        assert!(b.validate_int(meta(0, 0, 0)).is_ok());
        assert!(b.validate_float(meta(0, 0, 0), 0.0, 0.0).is_ok());
    }

    #[test]
    fn required_storage_must_cover_the_last_partial_bit_value() {
        let mut b = budget();
        assert!(
            matches!(b.validate_int(meta(3,1,3)),Err(PackedError::Invalid(message)) if message.contains("Truncated"))
        );
        assert!(b.validate_float(meta(9, 1, 1), 1.0, 0.0).is_err());
        assert_eq!(b.usage(), PackedUsage::default());
        assert!(b.validate_int(meta(3, 2, 3)).is_ok());
    }

    #[test]
    fn payload_span_accounts_for_both_alignments_and_bitsize_before_seek() {
        let b = budget();
        let span = b.preflight_payload(2, 2, 16, 24).unwrap();
        assert_eq!(
            span,
            PackedSpan {
                data_end: 18,
                bit_size_offset: 20,
                end_offset: 24
            }
        );
        for len in [17, 18, 19, 20, 21, 22, 23] {
            assert!(b.preflight_payload(2, 2, 16, len).is_err());
        }
        assert_eq!(b.usage(), PackedUsage::default());
    }

    #[test]
    fn all_offset_storage_and_product_overflows_fail_without_wrapping() {
        let b = budget();
        assert!(b.preflight_payload(1, 1, u64::MAX, 24).is_err());
        assert!(b.preflight_payload(1, u64::MAX, 16, 24).is_err());
        assert!(required_storage(u64::MAX, 32).is_err());
        assert!(required_storage(u64::MAX / 32 + 1, 32).is_err());
        assert!(required_storage(u64::MAX, 1).is_err());
        assert!(aligned4(u64::MAX).is_err());
        assert!(capped_add(u64::MAX, 1, u64::MAX, "test").is_err());
    }

    #[test]
    fn aggregate_item_payload_expansion_and_work_budgets_are_separate() {
        for (limits, first, second, label) in [
            (
                PackedLimits {
                    maximum_items: 3,
                    ..Default::default()
                },
                meta(2, 1, 1),
                meta(2, 1, 1),
                "NumItems",
            ),
            (
                PackedLimits {
                    maximum_source_bytes: 3,
                    ..Default::default()
                },
                meta(1, 2, 1),
                meta(1, 2, 1),
                "payload bytes",
            ),
            (
                PackedLimits {
                    maximum_expanded_bytes: 12,
                    ..Default::default()
                },
                meta(2, 1, 1),
                meta(2, 1, 1),
                "expanded bytes",
            ),
            (
                PackedLimits {
                    maximum_work_units: 12,
                    ..Default::default()
                },
                meta(1, 1, 8),
                meta(1, 1, 8),
                "work",
            ),
        ] {
            let mut b = PackedBudget::new(limits).unwrap();
            b.validate_int(first).unwrap();
            let before = b.usage();
            assert!(
                matches!(b.validate_int(second),Err(PackedError::Budget(message)) if message.contains(label))
            );
            assert_eq!(b.usage(), before);
        }
    }

    #[test]
    fn aggregate_header_caps_are_checked_before_payload_skip_plan() {
        let mut b = PackedBudget::new(PackedLimits {
            maximum_items: 3,
            ..Default::default()
        })
        .unwrap();
        b.validate_int(meta(2, 1, 1)).unwrap();
        assert!(
            matches!(b.preflight_payload(2,1,16,24),Err(PackedError::Budget(message)) if message.contains("NumItems"))
        );
        let b = PackedBudget::new(PackedLimits {
            maximum_expanded_bytes: 4,
            ..Default::default()
        })
        .unwrap();
        assert!(
            matches!(b.preflight_payload(2,0,16,20),Err(PackedError::Budget(message)) if message.contains("expanded bytes"))
        );
    }

    #[test]
    fn invalid_or_weakened_constructor_caps_are_refused() {
        for limits in [
            PackedLimits {
                maximum_items: 0,
                ..Default::default()
            },
            PackedLimits {
                maximum_items: MAX_ITEMS + 1,
                ..Default::default()
            },
            PackedLimits {
                maximum_source_bytes: MAX_SOURCE_BYTES + 1,
                ..Default::default()
            },
            PackedLimits {
                maximum_expanded_bytes: MAX_EXPANDED_BYTES + 1,
                ..Default::default()
            },
            PackedLimits {
                maximum_work_units: MAX_WORK + 1,
                ..Default::default()
            },
        ] {
            assert!(PackedBudget::new(limits).is_err());
        }
    }
}
