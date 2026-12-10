//! Pure normal-branch ordering of source ground checks, separate from physics.
//!
//! Pinned U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203, paths under
//! Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs:
//! _isGrounded starts false (180); checkGround clears material state (726-766);
//! ordinary simulate snapshots its OLD cached grounded value BEFORE the pre
//! check (1176-1177). The post check uses that snapshot (1347-1351), not the pre
//! result. Local LoadingUI blocking skips the move/landing branch (1331), whereas
//! a disabled controller skips only Move and does not skip the post check.
//! Raw source SHA-256: 4c05367ddfc99f08700c4b851a43b766d0981627bd737d6bd9d47c137420c7b4.
//! See repository LICENSE.txt and THIRDPARTYNOTICES.txt.
//!
//! This helper performs no queries, movement, mode selection or playback. Query
//! eligibility, the CCT role/enabled gate, CLIMB Tile/SWIM Water overrides,
//! terrain lookup coordinates and Rigidbody routing belong to the caller's
//! check evaluator. CLIMB/SWIM/DRIVING/SITTING are separate source simulate
//! branches: record their single check instead of entering this normal plan.
//! Signed impact velocity and dedicated/resimulation/stance/clip gates remain
//! outside this phase helper. A landing candidate is not an audible landing.

use std::{error::Error, fmt};

/// A completed, caller-evaluated check. Material is replaced on every check;
/// None never inherits the preceding check's surface. Copy IDs avoid owning
/// strings or self-referential borrows into the client's scene cache.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundSample<M: Copy> {
    query_feet: [f32; 3],
    grounded: bool,
    material: Option<M>,
}

impl<M: Copy> GroundSample<M> {
    /// Accept an already resolved source check, including explicit mode/water
    /// overrides. The caller supplies evidence; this is not a geometry proof.
    /// query_feet records the transform position used for material resolution,
    /// which is not the event's later emission position or necessarily hit.point.
    pub fn new(
        query_feet: [f32; 3],
        grounded: bool,
        material: Option<M>,
    ) -> Result<Self, GroundPhaseError> {
        if query_feet.iter().any(|value| !value.is_finite()) {
            return Err(GroundPhaseError::InvalidQueryPosition);
        }
        // The underwater override can select Water while a non-SWIM stance
        // still has no cast/CCT grounding. Do not invent a material=>grounded
        // invariant for an already evaluated source check (SDK753-756).
        Ok(Self {
            query_feet,
            grounded,
            material,
        })
    }

    /// Ordinary dry check: a hit can ground without a known physical material.
    /// controller_grounded_override must already be gated by the source
    /// (local player OR server) AND controller.enabled AND controller.isGrounded.
    /// That fallback grounds a miss but never manufactures a material.
    pub fn from_cast(
        query_feet: [f32; 3],
        cast_hit: bool,
        cast_material: Option<M>,
        controller_grounded_override: bool,
    ) -> Result<Self, GroundPhaseError> {
        if !cast_hit && cast_material.is_some() {
            return Err(GroundPhaseError::MaterialWithoutCastHit);
        }
        Self::new(
            query_feet,
            cast_hit || controller_grounded_override,
            cast_material,
        )
    }

    pub fn query_feet(&self) -> [f32; 3] {
        self.query_feet
    }
    pub fn grounded(&self) -> bool {
        self.grounded
    }
    pub fn material(&self) -> Option<M> {
        self.material
    }
}

/// Selection of the source branch, not whether displacement or CCT Move ran.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NormalBranch {
    MoveAndLanding,
    LocalLoadingBlocked,
}

/// Source audio/checkGround state. Never initialize or update this from the
/// native Player.grounded flag or from a native solver's landed edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceGroundState<M: Copy> {
    current: Option<GroundSample<M>>,
}

impl<M: Copy> Default for SourceGroundState<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M: Copy> SourceGroundState<M> {
    /// A fresh source component's _isGrounded is false and no check has run.
    pub const fn new() -> Self {
        Self { current: None }
    }

    pub fn cached_grounded(&self) -> bool {
        self.current.is_some_and(|sample| sample.grounded)
    }

    /// Latest completed source check, retained for frame-based footsteps.
    pub fn current(&self) -> Option<GroundSample<M>> {
        self.current
    }

    /// CLIMB/SWIM/DRIVING/SITTING each evaluate one check in their own source
    /// simulate branch. This caches that result without generating a landing.
    /// For example the caller may supply a confirmed Tile ID for CLIMB.
    pub fn record_single_check(&mut self, sample: GroundSample<M>) {
        self.current = Some(sample);
    }

    /// Capture the old source cache before installing the new pre-check result.
    /// State is committed only by a successful finish, so a missing/unexpected
    /// post check cannot partially update the cache. Dropping this plan aborts it.
    pub fn begin(&mut self, pre: GroundSample<M>) -> NormalGroundPhase<'_, M> {
        let was_grounded = self.cached_grounded();
        NormalGroundPhase {
            state: self,
            was_grounded,
            pre,
        }
    }
}

/// One normal source tick. Its mutable borrow prevents overlapping/out-of-order
/// updates of the same cache, while leaving the player's physics independent.
pub struct NormalGroundPhase<'state, M: Copy> {
    state: &'state mut SourceGroundState<M>,
    was_grounded: bool,
    pre: GroundSample<M>,
}

impl<M: Copy> NormalGroundPhase<'_, M> {
    pub fn was_grounded(&self) -> bool {
        self.was_grounded
    }
    pub fn pre(&self) -> GroundSample<M> {
        self.pre
    }

    pub fn needs_post_query(&self, branch: NormalBranch) -> bool {
        branch == NormalBranch::MoveAndLanding && !self.was_grounded
    }

    pub fn finish(
        self,
        branch: NormalBranch,
        post: Option<GroundSample<M>>,
    ) -> Result<GroundPhaseOutcome<M>, GroundPhaseError> {
        let (current, landing) = if self.needs_post_query(branch) {
            let post = post.ok_or(GroundPhaseError::MissingPostQuery)?;
            (post, post.grounded.then_some(post))
        } else {
            if post.is_some() {
                return Err(GroundPhaseError::UnexpectedPostQuery);
            }
            (self.pre, None)
        };
        self.state.current = Some(current);
        Ok(GroundPhaseOutcome { current, landing })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundPhaseOutcome<M: Copy> {
    /// Retained result for future footsteps. This can intentionally be PRE even
    /// when the player has moved onto another material or walked off an edge.
    pub current: GroundSample<M>,
    /// POST grounded candidate only. It can have material=None after CCT fallback.
    /// The caller still needs the signed pre-recalculation CheckedMove velocity
    /// and all source sound gates; this is not evidence that a sound was played.
    pub landing: Option<GroundSample<M>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GroundPhaseError {
    InvalidQueryPosition,
    MaterialWithoutCastHit,
    MissingPostQuery,
    UnexpectedPostQuery,
}

impl fmt::Display for GroundPhaseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidQueryPosition => "ground sample position must be finite",
            Self::MaterialWithoutCastHit => "a cast miss cannot select a hit material",
            Self::MissingPostQuery => "source normal branch requires a post ground check",
            Self::UnexpectedPostQuery => "source branch must retain its pre ground check",
        })
    }
}
impl Error for GroundPhaseError {}

#[cfg(test)]
mod tests;
