//! PlayerQuests.setFlag stores a signed value per player and signals every
//! assignment, including repeated assignments of the same value.
use std::collections::BTreeMap;

#[derive(Default, Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QuestFlags {
    flags: BTreeMap<u16, i16>,
    revision: u64,
}

impl QuestFlags {
    pub fn get(&self, id: u16) -> Option<i16> {
        self.flags.get(&id).copied()
    }

    pub fn set(&mut self, id: u16, value: i16) {
        self.flags.insert(id, value);
        self.revision = self.revision.wrapping_add(1);
    }

    /// Could this table follow the previous one using only calls to set?
    /// The caller supplies its own permitted assignments. Earlier signed
    /// values are never restricted unless a new assignment changed them.
    pub fn can_follow_by_set(
        &self,
        before: &Self,
        limit: u64,
        allowed: impl Fn(u16, i16) -> bool,
    ) -> bool {
        let assignments = self.revision.wrapping_sub(before.revision);
        if assignments > limit {
            return false;
        }
        if assignments == 0 {
            return self.flags == before.flags;
        }
        let Some(added) = self.flags.len().checked_sub(before.flags.len()) else {
            return false;
        };
        if added as u64 > assignments {
            return false;
        }
        let mut available = assignments;
        let mut existing = 0;
        let mut possible_repeat = false;
        for (&id, &val) in &self.flags {
            let prior = before.get(id);
            if prior.is_some() {
                existing += 1;
            }
            if prior != Some(val) {
                if available == 0 || !allowed(id, val) {
                    return false;
                }
                available -= 1;
            } else if available == assignments && !possible_repeat {
                possible_repeat = allowed(id, val);
            }
        }
        // Every old key survives. When nothing changed, the last write
        // must still be a legal assignment of one of the current values.
        existing == before.flags.len() && (available < assignments || possible_repeat)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_changes_repeats_and_wraparound_preserve_the_history_of_keys() {
        let mut old = QuestFlags::default();
        old.set(10, -1);
        old.revision = u64::MAX;
        let mut next = old.clone();
        assert!(next.can_follow_by_set(&old, 0, |_, _| true));
        next.set(10, -1);
        assert!(next.can_follow_by_set(&old, 1, |_, _| true));
        assert!(!next.can_follow_by_set(&old, 0, |_, _| true));
        assert!(!next.can_follow_by_set(&old, 1, |_, v| v == 1));
        let mut different = next.clone();
        different.set(12, 1);
        assert!(different.can_follow_by_set(&old, 2, |k, v| (k, v) == (12, 1)));
        assert!(!different.can_follow_by_set(&old, 2, |k, _| k == 10));
        next.set(11, i16::MIN);
        next.set(10, i16::MAX);
        assert!(next.can_follow_by_set(&old, 3, |_, _| true));
        next.revision = 0;
        assert!(!next.can_follow_by_set(&old, 1, |_, _| true));
        next.flags.remove(&10);
        assert!(!next.can_follow_by_set(&old, 1, |_, _| true));
        let blank = QuestFlags::default();
        let mut impossible = blank.clone();
        impossible.revision = 1;
        assert!(!impossible.can_follow_by_set(&blank, 1, |_, _| true));
    }

    #[test]
    fn repeat_assignment_is_an_update_even_when_value_stays_equal() {
        let mut flags = QuestFlags::default();
        assert_eq!(flags.get(41), None);
        flags.set(45, -1);
        for (i, n) in [0, -1, 1, 1].into_iter().enumerate() {
            flags.set(41, n);
            assert_eq!(flags.revision(), i as u64 + 2);
            assert_eq!(flags.get(41), Some(n));
            assert_eq!(flags.get(45), Some(-1));
        }
    }
}
