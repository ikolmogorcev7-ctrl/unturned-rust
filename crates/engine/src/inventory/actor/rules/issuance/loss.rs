//! Necessary counts across the entire closed group. Never assume a
//! particular seat used an item just because it owns the result now.
use super::{BTreeMap, DefinitionId, GroupIssuance, ItemAction, Operation};

#[derive(Default)]
pub(super) struct OutputCount {
    pub(super) present: usize,
    possible_returns: usize,
    required: usize,
}

#[derive(Default)]
struct Material {
    purify: bool,
    // More than one recipe may eventually accept the same material.
    // Count only what is forced even then.
    recipes: Vec<(DefinitionId, usize)>,
    missing: usize,
    mandatory: usize,
}

impl Material {
    fn can_spend(&self, issue: bool) -> bool {
        self.purify || (issue && !self.recipes.is_empty())
    }
}

impl GroupIssuance<'_> {
    pub(super) fn valid_losses(
        self,
        issued: usize,
        present: usize,
        last_present: bool,
        mut outputs: BTreeMap<DefinitionId, OutputCount>,
    ) -> bool {
        let mut materials = BTreeMap::<DefinitionId, Material>::new();
        for r in self.rules.book.recipes.values() {
            let m = materials.entry(r.material).or_default();
            match r.operation {
                Operation::Purify => m.purify = true,
                Operation::Combine => m.recipes.push((r.product, r.count.into())),
            }
        }
        let rules = self.rules;
        let consume = |kind| {
            matches!(
                rules.get(kind).and_then(|r| r.action),
                Some(ItemAction::Consume { .. })
            )
        };

        // The last ID issued cannot have disappeared through an operation
        // that would have issued a successor. Earlier products can also
        // disappear by funding another recipe or returning a container.
        if present < issued
            && !self.products.iter().any(|&kind| {
                materials
                    .get(&kind)
                    .is_some_and(|m| m.can_spend(last_present))
                    || (consume(kind) && (last_present || rules.returned_item(kind).is_none()))
            })
        {
            return false;
        }

        // Every initial ID left in this map is absent from all seats and
        // the shared ground. Only a specific action can have spent it.
        for kind in self.initial.into_values() {
            let material = materials.get_mut(&kind);
            if let Some(output) = rules.returned_item(kind) {
                let entry = outputs.entry(output).or_default();
                entry.possible_returns += 1;
                entry.required += usize::from(!material.is_some_and(|m| m.can_spend(issued != 0)));
                continue;
            }
            if let Some(m) = material {
                m.missing += 1;
                if !m.purify && !consume(kind) {
                    m.mandatory += 1;
                }
            } else if !consume(kind) {
                return false;
            }
        }

        // Every issuance consumes a previous ID. Count a missing generated
        // item or potential container source at most once in the upper bound.
        // Other inputs can only issue through a full recipe batch.
        let mut maximum = if self.can_combine {
            issued - present
        } else {
            0
        };
        let mut mandatory = outputs.values().map(|o| o.required).sum::<usize>();
        for (kind, m) in &materials {
            if m.missing == 0 || m.recipes.is_empty() {
                continue;
            }
            let small = m.recipes.iter().map(|r| r.1).min().unwrap();
            let large = m.recipes.iter().map(|r| r.1).max().unwrap();
            maximum += m.missing / small;
            let batches = m.mandatory.div_ceil(large);
            mandatory += batches;
            if let &[(product, count)] = m.recipes.as_slice() {
                // No later instance could have filled a partial batch.
                if !self.products.contains(kind) && !m.mandatory.is_multiple_of(count) {
                    return false;
                }
                outputs.entry(product).or_default().required += batches;
            }
        }
        // A visible result can satisfy a forced issuance, so compare the
        // bounds independently rather than charging for the same ID twice.
        let mut minimum = 0;
        for (kind, out) in outputs {
            if out.present < out.required
                && !consume(kind)
                && !materials
                    .get(&kind)
                    .is_some_and(|m| m.can_spend(issued != 0))
            {
                return false;
            }
            if !self.can_combine && out.present > out.possible_returns {
                return false;
            }
            minimum += out.present.max(out.required);
            maximum += out.possible_returns;
        }
        mandatory.max(minimum) <= issued && issued <= maximum
    }
}
