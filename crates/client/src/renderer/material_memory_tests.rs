//! GPU016-B pure successful-allocation bookkeeping. No fake Device/Renderer.
use super::materials::{
    AllocationAccountingError as Error, AllocationUsage as Usage,
    MaterialAllocationSummary as Summary,
};

fn live(bytes: u64) -> Usage {
    Usage::from_live_parts(true, bytes).unwrap()
}
fn images() -> Usage {
    [live(512), live(1024), live(2048)]
        .into_iter()
        .try_fold(Usage::default(), Usage::checked_add)
        .unwrap()
}

#[test]
fn material_memory_live_handle_and_size_pairs_are_checked() {
    assert_eq!(Usage::from_live_parts(false, 0).unwrap(), Usage::default());
    assert_eq!(
        live(1),
        Usage {
            allocations: 1,
            bytes: 1
        }
    );
    assert_eq!(
        live(4096),
        Usage {
            allocations: 1,
            bytes: 4096
        }
    );
    assert_eq!(
        live(u64::MAX),
        Usage {
            allocations: 1,
            bytes: u64::MAX
        }
    );
    assert_eq!(
        Usage::from_live_parts(false, 1),
        Err(Error::AccountingInvariant)
    );
    assert_eq!(
        Usage::from_live_parts(false, u64::MAX),
        Err(Error::AccountingInvariant)
    );
    assert_eq!(
        Usage::from_live_parts(true, 0),
        Err(Error::AccountingInvariant)
    );
}

#[test]
fn material_memory_add_validates_aggregate_pairs_and_empty_identity() {
    let value = images();
    assert_eq!(
        value,
        Usage {
            allocations: 3,
            bytes: 3584
        }
    );
    assert_eq!(Usage::default().checked_add(value).unwrap(), value);
    assert_eq!(value.checked_add(Usage::default()).unwrap(), value);
    for bad in [
        Usage {
            allocations: 0,
            bytes: 1,
        },
        Usage {
            allocations: 1,
            bytes: 0,
        },
    ] {
        assert_eq!(
            bad.checked_add(Usage::default()),
            Err(Error::AccountingInvariant)
        );
        assert_eq!(
            Usage::default().checked_add(bad),
            Err(Error::AccountingInvariant)
        );
        assert_eq!(live(64).checked_add(bad), Err(Error::AccountingInvariant));
        assert_eq!(bad.checked_add(live(64)), Err(Error::AccountingInvariant));
    }
    assert_eq!(
        live(64)
            .checked_add(live(128))
            .unwrap()
            .checked_add(live(256))
            .unwrap(),
        live(64)
            .checked_add(live(128).checked_add(live(256)).unwrap())
            .unwrap()
    );
}

#[test]
fn material_memory_count_overflow_is_separate_from_byte_overflow() {
    let maximum_count = Usage {
        allocations: u32::MAX,
        bytes: u64::from(u32::MAX),
    };
    // Both byte additions below remain representable; only the count overflows.
    assert_eq!(
        maximum_count.checked_add(live(1)),
        Err(Error::AllocationCountOverflow)
    );
    assert_eq!(
        live(1).checked_add(maximum_count),
        Err(Error::AllocationCountOverflow)
    );
    let last = Usage {
        allocations: u32::MAX - 1,
        bytes: u64::from(u32::MAX - 1),
    };
    assert_eq!(last.checked_add(live(1)).unwrap(), maximum_count);
    // Here counts1+1 fit. Only successful requested bytes overflow.
    assert_eq!(
        live(u64::MAX).checked_add(live(1)),
        Err(Error::AllocationBytesOverflow)
    );
    assert_eq!(
        live(1).checked_add(live(u64::MAX)),
        Err(Error::AllocationBytesOverflow)
    );
    assert_eq!(
        live(u64::MAX - 1).checked_add(live(1)).unwrap(),
        Usage {
            allocations: 2,
            bytes: u64::MAX
        }
    );
}

#[test]
fn material_memory_categories_keep_images_and_optional_light_separate() {
    let empty = Usage::default();
    let unlit = Summary::from_categories(live(4096), images(), empty, empty).unwrap();
    assert_eq!(unlit.geometry, live(4096));
    assert_eq!(
        unlit.texture_images,
        Usage {
            allocations: 3,
            bytes: 3584
        }
    );
    assert_eq!(unlit.light_uniform, empty);
    assert_eq!(unlit.retained_staging, empty);
    assert_eq!(
        unlit.resident_material,
        Usage {
            allocations: 4,
            bytes: 7680
        }
    );
    assert_eq!(unlit.tracked_material, unlit.resident_material);
    //320 is an authored requested-size test value, not LIGHT_BYTES288 or a
    // claimed driver requirement. Logical payload must not replace allocation.
    let lambert = Summary::from_categories(live(4096), images(), live(320), empty).unwrap();
    assert_eq!(lambert.light_uniform, live(320));
    assert_eq!(
        lambert.resident_material,
        Usage {
            allocations: 5,
            bytes: 8000
        }
    );
    assert_eq!(lambert.tracked_material, lambert.resident_material);
    let zero = Summary::from_categories(empty, empty, empty, empty).unwrap();
    assert_eq!(zero.resident_material, empty);
    assert_eq!(zero.tracked_material, empty);
}

#[test]
fn material_memory_retained_staging_is_tracked_once_and_not_resident() {
    let staging = live(256).checked_add(live(768)).unwrap();
    let before_free = Summary::from_categories(live(4096), images(), live(320), staging).unwrap();
    assert_eq!(
        before_free.retained_staging,
        Usage {
            allocations: 2,
            bytes: 1024
        }
    );
    assert_eq!(
        before_free.resident_material,
        Usage {
            allocations: 5,
            bytes: 8000
        }
    );
    assert_eq!(
        before_free.tracked_material,
        Usage {
            allocations: 7,
            bytes: 9024
        }
    );
    assert_eq!(
        before_free.tracked_material,
        before_free.resident_material.checked_add(staging).unwrap()
    );
    let after_free =
        Summary::from_categories(live(4096), images(), live(320), Usage::default()).unwrap();
    assert_eq!(after_free.resident_material, before_free.resident_material);
    assert_eq!(after_free.tracked_material, before_free.resident_material);
    assert_eq!(
        after_free.tracked_material.allocations + staging.allocations,
        before_free.tracked_material.allocations
    );
    assert_eq!(
        after_free.tracked_material.bytes + staging.bytes,
        before_free.tracked_material.bytes
    );
}

#[test]
fn material_memory_summary_rejects_bad_categories_and_propagates_both_overflows() {
    for bad in [
        Usage {
            allocations: 0,
            bytes: 8,
        },
        Usage {
            allocations: 1,
            bytes: 0,
        },
    ] {
        for category in 0..4 {
            let mut fields = [Usage::default(); 4];
            fields[category] = bad;
            assert_eq!(
                Summary::from_categories(fields[0], fields[1], fields[2], fields[3]),
                Err(Error::AccountingInvariant)
            );
        }
    }
    let maximum_count = Usage {
        allocations: u32::MAX,
        bytes: u64::from(u32::MAX),
    };
    assert_eq!(
        Summary::from_categories(live(1), maximum_count, Usage::default(), Usage::default()),
        Err(Error::AllocationCountOverflow)
    );
    assert_eq!(
        Summary::from_categories(Usage::default(), maximum_count, Usage::default(), live(1)),
        Err(Error::AllocationCountOverflow)
    );
    assert_eq!(
        Summary::from_categories(live(u64::MAX), live(1), Usage::default(), Usage::default()),
        Err(Error::AllocationBytesOverflow)
    );
    assert_eq!(
        Summary::from_categories(live(u64::MAX), Usage::default(), Usage::default(), live(1)),
        Err(Error::AllocationBytesOverflow)
    );
}

#[test]
fn material_memory_numeric_transitions_do_not_publish_requirements_queries() {
    // These are numeric state transitions, not a fake VkDeviceMemory owner or
    // proof that a real allocate/bind/map/free failure was injected.
    let mut is_live = false;
    let mut saved_bytes = 0;
    assert_eq!(
        Usage::from_live_parts(is_live, saved_bytes).unwrap(),
        Usage::default()
    );
    let queried_requirement = 4096;
    // Merely querying requirements, or failing before allocation succeeds,
    // leaves the saved null/zero pair unchanged.
    assert_eq!(
        Usage::from_live_parts(is_live, saved_bytes).unwrap(),
        Usage::default()
    );
    assert_eq!(
        Usage::from_live_parts(is_live, queried_requirement),
        Err(Error::AccountingInvariant)
    );
    is_live = true;
    saved_bytes = queried_requirement;
    let allocated = Usage::from_live_parts(is_live, saved_bytes).unwrap();
    assert_eq!(allocated, live(4096));
    // A later failure does not turn a successful live allocation into zero.
    assert_eq!(
        Usage::from_live_parts(is_live, saved_bytes).unwrap(),
        allocated
    );
    assert_eq!(
        Usage::from_live_parts(true, 0),
        Err(Error::AccountingInvariant)
    );
    assert_eq!(
        Usage::from_live_parts(false, saved_bytes),
        Err(Error::AccountingInvariant)
    );
    // Model the completed free and pair reset, with no claimed Vulkan call.
    is_live = false;
    saved_bytes = 0;
    assert_eq!(
        Usage::from_live_parts(is_live, saved_bytes).unwrap(),
        Usage::default()
    );
}

#[test]
fn material_memory_summary_is_copy_value_and_excludes_other_owner_scopes() {
    fn is_copy<T: Copy>() {}
    is_copy::<Usage>();
    is_copy::<Summary>();
    let material =
        Summary::from_categories(live(4096), images(), live(320), Usage::default()).unwrap();
    let original = material;
    let mut returned_copy = material;
    returned_copy.geometry.bytes = 1;
    assert_eq!(material, original);
    assert_ne!(returned_copy, material);
    // Main/depth/readback/legacy texture/character are not summary categories.
    // Their separate usage is deliberately not supplied to from_categories.
    let outside = Usage {
        allocations: 8,
        bytes: 30_000_672,
    };
    let hypothetical_all_owners = outside.checked_add(material.tracked_material).unwrap();
    assert_eq!(
        material.resident_material,
        Usage {
            allocations: 5,
            bytes: 8000
        }
    );
    assert_eq!(material.tracked_material, material.resident_material);
    assert_ne!(material.tracked_material, hypothetical_all_owners);
    assert_eq!(
        material.tracked_material.allocations,
        hypothetical_all_owners.allocations - outside.allocations
    );
    assert_eq!(
        material.tracked_material.bytes,
        hypothetical_all_owners.bytes - outside.bytes
    );
}
