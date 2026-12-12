//! GPU015 pure admission/accounting tests. No fake Renderer or Vulkan device.
use super::character::{CharacterHandle, CharacterMeshInput, CharacterPlan};
use super::{
    CharacterProfile, check_allocation_allowance, checked_live_allocation_count,
    validate_character_profile,
};
use glam::Mat4;
use native_engine::rig::Affine;
use std::sync::Arc;

#[test]
fn material_character_profile_matrix_preserves_v1_and_reverse_rejection() {
    use CharacterProfile::{Legacy, Material};
    // Same typed gate is used by install (no geometry) and draw. A legacy
    // geometry argument is allowed only with the legacy Renderer/profile.
    let cases = [
        (Legacy, false, false, true),
        (Legacy, false, true, true),
        (Legacy, true, false, false),
        (Legacy, true, true, false),
        (Material, false, false, false),
        (Material, false, true, false),
        (Material, true, false, true),
        (Material, true, true, false),
    ];
    for (profile, has_material, has_legacy_geometry, accepted) in cases {
        assert_eq!(
            validate_character_profile(profile, has_material, has_legacy_geometry).is_ok(),
            accepted,
            "material_profile={} material={has_material} legacy_geometry={has_legacy_geometry}",
            matches!(profile, Material)
        );
    }
}

#[test]
fn material_character_live_counts_cover_all_actual_owner_categories() {
    // Owner ordering below is explicit test notation, not a second production
    // owner model: mainVBO, depth, readback, legacyImage, materialGeometry,
    // residentMaterialImages, optionalLight, oldCharacter, candidateCharacter.
    let cases: [(&[u32], u32); 9] = [
        (&[], 0),
        (&[0, 0, 0, 0, 0, 0, 0, 0, 0], 0),
        (&[1, 1, 0, 1, 0, 0, 0, 0, 0], 3), // legacy without capture
        (&[1, 1, 1, 1, 0, 0, 0, 0, 0], 4), // legacy with capture
        (&[0, 1, 1, 0, 1, 2, 0, 0, 0], 5), // unlit, two resources
        (&[0, 1, 1, 0, 1, 3, 1, 0, 0], 7), // Lambert, three resources
        (&[0, 1, 1, 0, 1, 64, 1, 0, 0], 68), // full material resource cap
        (&[1, 1, 1, 1, 0, 0, 0, 4, 4], 12), // legacy old+candidate
        (&[0, 1, 1, 0, 1, 64, 1, 4, 4], 76), // material old+candidate
    ];
    for (parts, expected) in cases {
        assert_eq!(checked_live_allocation_count(parts).unwrap(), expected);
    }
    // Resource count is not a boolean MaterialGpu-present flag. Geometry and
    // each resident image, plus the optional Lambert UBO, must all contribute.
    assert_eq!(checked_live_allocation_count(&[1, 64, 1]).unwrap(), 66);
    assert_eq!(checked_live_allocation_count(&[1, 1, 0]).unwrap(), 2);
    assert_eq!(checked_live_allocation_count(&[1, 4, 0]).unwrap(), 5);
}

#[test]
fn material_character_allocation_allowance_checks_exact_and_near_capacity() {
    assert_eq!(check_allocation_allowance(0, 0, 0).unwrap(), 0);
    assert!(check_allocation_allowance(0, 1, 0).is_err());
    assert_eq!(check_allocation_allowance(7, 1, 8).unwrap(), 8);
    assert!(check_allocation_allowance(8, 1, 8).is_err());
    assert!(check_allocation_allowance(9, 0, 8).is_err());
    let legacy_other = checked_live_allocation_count(&[1, 1, 1, 1]).unwrap();
    let old_and_other = checked_live_allocation_count(&[legacy_other, 4]).unwrap();
    for candidate_count in 1..=4 {
        assert_eq!(
            check_allocation_allowance(old_and_other, candidate_count, 12).unwrap(),
            8 + candidate_count
        );
    }
    assert!(check_allocation_allowance(old_and_other, 4, 11).is_err());
    let maximum_material = checked_live_allocation_count(&[0, 1, 1, 0, 1, 64, 1, 4, 4]).unwrap();
    assert_eq!(
        check_allocation_allowance(maximum_material, 0, 76).unwrap(),
        76
    );
    assert!(check_allocation_allowance(maximum_material, 1, 76).is_err());
    // The recreate depth/readback check must also enforce the allowance when
    // no character is installed: material owners still occupy real allocations.
    // shared geometry1 + resident images3 + light1 + depth1 + readback1
    let material_without_character = checked_live_allocation_count(&[1, 3, 1, 1, 1]).unwrap();
    assert!(check_allocation_allowance(material_without_character, 1, 7).is_err());
    assert_eq!(
        check_allocation_allowance(material_without_character, 1, 8).unwrap(),
        8
    );
}

#[test]
fn material_character_allocation_arithmetic_rejects_overflow() {
    assert_eq!(
        checked_live_allocation_count(&[u32::MAX, 0]).unwrap(),
        u32::MAX
    );
    assert!(checked_live_allocation_count(&[u32::MAX, 1]).is_err());
    assert!(checked_live_allocation_count(&[u32::MAX - 3, 2, 2]).is_err());
    assert_eq!(
        check_allocation_allowance(u32::MAX - 1, 1, u32::MAX).unwrap(),
        u32::MAX
    );
    assert!(check_allocation_allowance(u32::MAX, 1, u32::MAX).is_err());
    assert!(check_allocation_allowance(1, u32::MAX, u32::MAX).is_err());
    assert!(check_allocation_allowance(u32::MAX, u32::MAX, u32::MAX).is_err());
}

fn native_plan() -> Arc<CharacterPlan> {
    Arc::new(
        CharacterPlan::new(
            [0x15; 32],
            &[CharacterMeshInput {
                vertex_count: 3,
                indices: &[2, 0, 1],
                tint: [0.25, 0.5, 0.75, 1.],
            }],
        )
        .unwrap(),
    )
}

#[test]
fn material_character_reuses_existing_opaque_handle_identity_without_flags() {
    let plan = native_plan();
    let installed = CharacterHandle::installed(Arc::clone(&plan));
    let shared = installed.clone();
    let reinstalled_same_plan = CharacterHandle::installed(Arc::clone(&plan));
    let other_renderer_marker = CharacterHandle::installed(Arc::clone(&plan));
    let equal_content_new_plan = CharacterHandle::installed(native_plan());
    assert!(installed.matches_installation(&shared));
    for other in [
        &reinstalled_same_plan,
        &other_renderer_marker,
        &equal_content_new_plan,
    ] {
        assert!(!installed.matches_installation(other));
    }
    assert!(Arc::ptr_eq(installed.plan(), reinstalled_same_plan.plan()));
    assert_eq!(
        installed.plan().content_generation(),
        equal_content_new_plan.plan().content_generation()
    );
    let positions = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
    let slices: [&[[f32; 3]]; 1] = [&positions];
    let models = [Affine::IDENTITY];
    let frame = installed.frame(15, &slices, &models).unwrap();
    frame.validate_for(&shared, &Mat4::IDENTITY).unwrap();
    for other in [
        &reinstalled_same_plan,
        &other_renderer_marker,
        &equal_content_new_plan,
    ] {
        assert!(frame.validate_for(other, &Mat4::IDENTITY).is_err());
    }
    // CPU-only marker checks do not claim a Vulkan owner exists. Actual
    // wrong-profile, stale/removed/foreign Renderer calls are GPU integration
    // tests; no private backend, ABI or source/profile flag is added here.
}
