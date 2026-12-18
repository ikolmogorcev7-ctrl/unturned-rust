use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Material {
    Tile,
    Wood,
    Gravel,
}

fn hit(feet: [f32; 3], material: Material) -> GroundSample<Material> {
    GroundSample::from_cast(feet, true, Some(material), false).unwrap()
}
fn miss(feet: [f32; 3]) -> GroundSample<Material> {
    GroundSample::from_cast(feet, false, None, false).unwrap()
}
const PRE: [f32; 3] = [1., 2., 3.];
const POST: [f32; 3] = [4., 2., 3.];

#[test]
fn fresh_cache_is_airborne_and_requires_post_even_when_pre_already_hits() {
    let mut state = SourceGroundState::new();
    assert!(!state.cached_grounded());
    assert!(state.current().is_none());
    let pre = hit(PRE, Material::Wood);
    let post = hit(POST, Material::Gravel);
    let phase = state.begin(pre);
    assert!(!phase.was_grounded());
    assert_eq!(phase.pre(), pre);
    assert!(phase.needs_post_query(NormalBranch::MoveAndLanding));
    let outcome = phase
        .finish(NormalBranch::MoveAndLanding, Some(post))
        .unwrap();
    assert_eq!(outcome.current, post);
    assert_eq!(outcome.landing, Some(post));
    assert_eq!(state.current(), Some(post));
    assert!(state.cached_grounded());
}

#[test]
fn cached_grounded_skips_post_even_when_new_pre_check_is_airborne() {
    let mut state = SourceGroundState::new();
    state.record_single_check(hit(PRE, Material::Wood));
    let pre = miss(PRE);
    let phase = state.begin(pre);
    assert!(phase.was_grounded());
    assert!(!phase.needs_post_query(NormalBranch::MoveAndLanding));
    let outcome = phase.finish(NormalBranch::MoveAndLanding, None).unwrap();
    assert_eq!(outcome.current, pre);
    assert!(outcome.landing.is_none());
    assert!(outcome.current.material().is_none());
    assert!(!state.cached_grounded());
    // The following tick, not this tick, now requests the post check.
    assert!(
        state
            .begin(miss(POST))
            .needs_post_query(NormalBranch::MoveAndLanding)
    );
}

#[test]
fn walking_across_a_material_boundary_retains_the_pre_check_and_its_position() {
    let mut state = SourceGroundState::new();
    state.record_single_check(hit(PRE, Material::Wood));
    let pre = hit(PRE, Material::Wood);
    // A native player may now move to POST over Gravel, but source must not
    // replace its material unless this source phase actually requests a query.
    let outcome = state
        .begin(pre)
        .finish(NormalBranch::MoveAndLanding, None)
        .unwrap();
    assert_eq!(outcome.current.material(), Some(Material::Wood));
    assert_eq!(outcome.current.query_feet(), PRE);
    assert_ne!(outcome.current.query_feet(), POST);
    assert!(outcome.landing.is_none());
}

#[test]
fn post_check_replaces_pre_material_including_when_pre_hit_then_post_misses() {
    let mut state = SourceGroundState::new();
    let outcome = state
        .begin(hit(PRE, Material::Wood))
        .finish(NormalBranch::MoveAndLanding, Some(miss(POST)))
        .unwrap();
    assert_eq!(outcome.current, miss(POST));
    assert!(outcome.current.material().is_none());
    assert!(outcome.landing.is_none());
    assert!(!state.cached_grounded());
}

#[test]
fn cct_grounded_miss_never_restores_a_previous_or_pre_check_material() {
    let fallback = GroundSample::from_cast(POST, false, None, true).unwrap();
    assert!(fallback.grounded());
    assert!(fallback.material().is_none());
    let mut state = SourceGroundState::new();
    let outcome = state
        .begin(hit(PRE, Material::Wood))
        .finish(NormalBranch::MoveAndLanding, Some(fallback))
        .unwrap();
    assert_eq!(outcome.current, fallback);
    // Grounding still makes a landing candidate, but it does not prove a clip
    // or surface. The audio resolver must not reuse the discarded Wood result.
    assert_eq!(outcome.landing, Some(fallback));
    assert!(outcome.landing.unwrap().material().is_none());

    let outcome = state
        .begin(GroundSample::from_cast(PRE, false, None, true).unwrap())
        .finish(NormalBranch::MoveAndLanding, None)
        .unwrap();
    assert!(outcome.current.grounded());
    assert!(outcome.current.material().is_none());
    assert!(outcome.landing.is_none());
}

#[test]
fn unknown_material_hit_still_grounds_without_selecting_an_alternative() {
    let unknown = GroundSample::<Material>::from_cast(PRE, true, None, false).unwrap();
    assert!(unknown.grounded());
    assert!(unknown.material().is_none());
    let mut state = SourceGroundState::new();
    let outcome = state
        .begin(miss(PRE))
        .finish(NormalBranch::MoveAndLanding, Some(unknown))
        .unwrap();
    assert_eq!(outcome.current, unknown);
    assert_eq!(outcome.landing, Some(unknown));
}

#[test]
fn loading_blocked_commits_only_pre_check_without_post_or_landing() {
    for cached in [false, true] {
        for pre_grounded in [false, true] {
            let mut state = SourceGroundState::new();
            if cached {
                state.record_single_check(hit(PRE, Material::Wood));
            }
            let pre = if pre_grounded {
                hit(PRE, Material::Gravel)
            } else {
                miss(PRE)
            };
            let phase = state.begin(pre);
            assert_eq!(phase.was_grounded(), cached);
            assert!(!phase.needs_post_query(NormalBranch::LocalLoadingBlocked));
            let outcome = phase
                .finish(NormalBranch::LocalLoadingBlocked, None)
                .unwrap();
            assert_eq!(outcome.current, pre);
            assert!(outcome.landing.is_none());
            assert_eq!(state.cached_grounded(), pre_grounded);
        }
    }
}

#[test]
fn zero_displacement_or_disabled_controller_does_not_skip_the_post_check() {
    // controller.enabled=false makes the caller's gated CCT override false,
    // but does not suppress the source after-Move block. Both checks can use
    // identical feet even though no native CCT Move/displacement took place.
    let pre = GroundSample::from_cast(PRE, true, Some(Material::Wood), false).unwrap();
    let post = GroundSample::from_cast(PRE, true, Some(Material::Wood), false).unwrap();
    let mut state = SourceGroundState::new();
    let phase = state.begin(pre);
    assert!(phase.needs_post_query(NormalBranch::MoveAndLanding));
    let outcome = phase
        .finish(NormalBranch::MoveAndLanding, Some(post))
        .unwrap();
    assert_eq!(outcome.current.query_feet(), PRE);
    assert_eq!(outcome.landing, Some(post));
}

#[test]
fn non_normal_single_check_caches_ladder_tile_without_a_normal_landing() {
    let mut state = SourceGroundState::new();
    // Source CLIMB supplies Tile and performs its own single check. Mode
    // evaluation remains outside this helper; no normal landing event is made.
    let ladder = GroundSample::new(PRE, true, Some(Material::Tile)).unwrap();
    state.record_single_check(ladder);
    assert_eq!(state.current(), Some(ladder));
    let phase = state.begin(miss(POST));
    assert!(phase.was_grounded());
    assert!(!phase.needs_post_query(NormalBranch::MoveAndLanding));
    let outcome = phase.finish(NormalBranch::MoveAndLanding, None).unwrap();
    assert!(outcome.current.material().is_none());
    assert!(outcome.landing.is_none());
}

#[test]
fn missing_unexpected_and_abandoned_post_plans_do_not_partially_commit() {
    let mut state = SourceGroundState::new();
    let before = state;
    assert_eq!(
        state
            .begin(hit(PRE, Material::Wood))
            .finish(NormalBranch::MoveAndLanding, None),
        Err(GroundPhaseError::MissingPostQuery)
    );
    assert_eq!(state, before);
    assert_eq!(
        state.begin(hit(PRE, Material::Wood)).finish(
            NormalBranch::LocalLoadingBlocked,
            Some(hit(POST, Material::Gravel))
        ),
        Err(GroundPhaseError::UnexpectedPostQuery)
    );
    assert_eq!(state, before);
    {
        let _abandoned = state.begin(hit(PRE, Material::Wood));
    }
    assert_eq!(state, before);

    state.record_single_check(hit(PRE, Material::Wood));
    let before = state;
    assert_eq!(
        state.begin(miss(PRE)).finish(
            NormalBranch::MoveAndLanding,
            Some(hit(POST, Material::Gravel))
        ),
        Err(GroundPhaseError::UnexpectedPostQuery)
    );
    assert_eq!(state, before);
}

#[test]
fn invalid_sample_evidence_is_rejected_without_state_or_material_defaults() {
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for axis in 0..3 {
            let mut feet = PRE;
            feet[axis] = value;
            assert_eq!(
                GroundSample::new(feet, true, Some(Material::Wood)),
                Err(GroundPhaseError::InvalidQueryPosition)
            );
        }
    }
    for controller_override in [false, true] {
        assert_eq!(
            GroundSample::from_cast(PRE, false, Some(Material::Wood), controller_override),
            Err(GroundPhaseError::MaterialWithoutCastHit)
        );
    }
    let airborne = GroundSample::<Material>::from_cast(PRE, false, None, false).unwrap();
    assert!(!airborne.grounded());
    assert!(airborne.material().is_none());
}

#[test]
fn copied_ids_and_borrowed_payloads_need_no_owned_string_or_player_state() {
    fn run(name: &str) -> GroundPhaseOutcome<&str> {
        let mut state = SourceGroundState::new();
        let pre = GroundSample::from_cast(PRE, true, Some(name), false).unwrap();
        let phase = state.begin(pre);
        let post = GroundSample::from_cast(POST, true, Some(name), false).unwrap();
        phase
            .finish(NormalBranch::MoveAndLanding, Some(post))
            .unwrap()
    }
    let name = String::from("caller-owned material");
    let result = run(&name);
    let copied = result;
    assert_eq!(result, copied);
    assert_eq!(result.current.material(), Some(name.as_str()));
    assert_eq!(result.landing, Some(result.current));
}

#[test]
fn evaluated_underwater_material_can_exist_without_ground_or_landing() {
    let mut state = SourceGroundState::new();
    let pre = GroundSample::new(PRE, false, Some("Water")).unwrap();
    let post = GroundSample::new(POST, false, Some("Water")).unwrap();
    let outcome = state
        .begin(pre)
        .finish(NormalBranch::MoveAndLanding, Some(post))
        .unwrap();
    assert!(!state.cached_grounded());
    assert_eq!(outcome.current.material(), Some("Water"));
    assert!(outcome.landing.is_none());
    // The dry cast-only constructor still refuses a material without a hit.
    assert_eq!(
        GroundSample::from_cast(PRE, false, Some("Water"), false),
        Err(GroundPhaseError::MaterialWithoutCastHit)
    );
}
