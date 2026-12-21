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

    pub fn revision(&self) -> u64 {
        self.revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
