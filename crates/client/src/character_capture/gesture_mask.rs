//! Recursive gesture selection from U3 SDK c8f74c43, CharacterAnimator.cs:36–63
//! and PlayerAnimator.cs:769–777,1709–1710. See LICENSE.txt, THIRDPARTYNOTICES.txt
//! and docs/agents/agent-3/GPU-034.md. Cache topology precedes runtime reparenting.
#[cfg(test)]
mod tests;

const MAX_NODES: usize = 256;

/// One bit per source cache node. Curve presence and motion do not affect membership.
#[derive(Debug)]
pub(super) struct GestureMask([u64; MAX_NODES / 64]);

impl GestureMask {
    const EMPTY: Self = Self([0; MAX_NODES / 64]);

    /// Build once for the supplied topology. The caller resolves the right shoulder
    /// for a salute, or both shoulders and the skull for a wave.
    pub(super) fn new(parents: &[Option<u32>], roots: &[u32]) -> Result<Self, &'static str> {
        let count = parents.len();
        if !(1..=MAX_NODES).contains(&count) {
            return Err("Gesture skeleton needs 1 to 256 nodes");
        }
        if !matches!(roots.len(), 1 | 3) {
            return Err("Expected one or three gesture branches");
        }
        let root = parents
            .iter()
            .position(Option::is_none)
            .ok_or("Missing skeleton root")?;
        for (i, &branch) in roots.iter().enumerate() {
            if branch >= count as u32 {
                return Err("Gesture branch index out of bounds");
            }
            if branch as usize == root {
                return Err("Gesture cannot select the skeleton root");
            }
            if roots[..i].contains(&branch) {
                return Err("Duplicate gesture branch");
            }
        }

        let mut mask = Self::EMPTY;
        let mut resolved = Self::EMPTY;
        resolved.insert(root);
        // Follow parents to a known ancestor, including in unselected subtrees.
        // Each valid path fits in 255 edges. A longer walk must repeat a node.
        let mut path = [0_u8; MAX_NODES];
        for start in 0..count {
            let mut node = start;
            let mut depth = 0;
            while !resolved.contains(node) {
                if depth == count {
                    return Err("Cycle in gesture skeleton");
                }
                path[depth] = node as u8;
                depth += 1;
                let parent = parents[node].ok_or("Multiple skeleton roots")?;
                if parent >= count as u32 {
                    return Err("Gesture parent index out of bounds");
                }
                node = parent as usize;
            }

            // Resolve parent first, retaining the original ordinal for every bit.
            let mut selected = mask.contains(node);
            for &child in path[..depth].iter().rev() {
                if roots.contains(&u32::from(child)) {
                    if selected {
                        return Err("Nested gesture branches");
                    }
                    selected = true;
                }
                if selected {
                    mask.insert(usize::from(child));
                }
                resolved.insert(usize::from(child));
            }
        }
        Ok(mask)
    }

    fn insert(&mut self, node: usize) {
        self.0[node / 64] |= 1_u64 << (node % 64);
    }

    /// Out-of-range indices have no membership, including unused bits in the last word.
    pub(super) fn contains(&self, node: usize) -> bool {
        self.0
            .get(node / 64)
            .is_some_and(|word| word & (1_u64 << (node % 64)) != 0)
    }
}
