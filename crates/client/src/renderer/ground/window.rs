//! Coarse selection for both ground meshes and particle emitters. Membership
//! follows the mesh base, independent of the physics pivot and Nearby grid.
use super::GroundItem;
use std::collections::{BTreeSet, HashMap};

type Cell = [i32; 3];

fn cell(p: [f32; 3]) -> Cell {
    p.map(|x| (x / super::visibility::MAX_DISTANCE).floor() as i32)
}

fn local(a: Cell, b: Cell) -> bool {
    a.into_iter().zip(b).all(|(i, j)| i.abs_diff(j) <= 2)
}

#[derive(Default)]
pub(crate) struct GroundWindow {
    buckets: HashMap<Cell, BTreeSet<usize>>,
    center: Option<Cell>,
    indices: Vec<usize>,
    view: Vec<GroundItem>,
    #[cfg(test)]
    visits: usize,
}

impl GroundWindow {
    pub fn rebuild(&mut self, drops: &[GroundItem]) {
        self.buckets.clear();
        self.center = None;
        for (index, item) in drops.iter().enumerate() {
            self.buckets
                .entry(cell(item.position))
                .or_default()
                .insert(index);
        }
    }

    pub fn moved(&mut self, index: usize, old: &GroundItem, new: &GroundItem) {
        let a = cell(old.position);
        let b = cell(new.position);
        if a != b {
            let previous = self.buckets.get_mut(&a).expect("indexed ground slot");
            previous.remove(&index);
            if previous.is_empty() {
                self.buckets.remove(&a);
            }
            self.buckets.entry(b).or_default().insert(index);
        }
        if self.center.is_some_and(|c| local(c, a) || local(c, b)) {
            self.center = None;
        }
    }

    pub fn get(&mut self, drops: &[GroundItem], feet: [f32; 3]) -> &[GroundItem] {
        let center = cell(feet);
        if self.center != Some(center) {
            self.center = Some(center);
            self.indices.clear();
            self.view.clear();
            // The extra cell covers round-off at the inclusive 64 m plane.
            let span = |n: i32| n.saturating_sub(2)..=n.saturating_add(2);
            for x in span(center[0]) {
                for y in span(center[1]) {
                    for z in span(center[2]) {
                        if let Some(bucket) = self.buckets.get(&[x, y, z]) {
                            self.indices.extend(bucket);
                        }
                    }
                }
            }
            // Preserve slot order for coincident items and equal distances.
            self.indices.sort_unstable();
            self.view.extend(self.indices.iter().map(|&i| drops[i]));
            #[cfg(test)]
            {
                self.visits += self.view.len();
            }
        }
        &self.view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focus_and_one_moving_drop_do_not_visit_the_sleeping_map() {
        for far in [1000, 10000] {
            let mut items: Vec<_> = (0..12 + far)
                .map(|id| GroundItem {
                    id: id + 1,
                    kind: 1,
                    rotation: glam::Quat::IDENTITY,
                    position: [if id < 12 { 0. } else { 800. }, 0., 0.],
                })
                .collect();
            items[0].position[0] = -64.;
            items[1].position[0] = 64.;
            items[2].position[0] = -0.01;
            let mut window = GroundWindow::default();
            window.rebuild(&items);
            assert_eq!(window.get(&items, [0.; 3]), &items[..12]);
            let mut frame = super::super::visibility::Frame::default();
            frame.ranges.insert(
                1,
                super::super::visibility::Range {
                    first: 0,
                    count: 3,
                    half: glam::Vec3::splat(0.05),
                },
            );
            for focus in [Some(10), Some(11), Some(12), None] {
                assert!(frame.set(
                    window.get(&items, [0.; 3]),
                    [0.; 3],
                    focus.map(|id| (id, [1.; 3]))
                ));
                frame.prepare(glam::Mat4::ZERO);
                assert_eq!(frame.mask.is_some(), focus.is_some());
                let visible: Vec<_> = frame.drawn().map(|d| d.id).collect();
                assert!(visible.contains(&1) && visible.contains(&2));
                assert_eq!(visible.contains(&12), focus == Some(12));
            }
            assert_eq!(frame.visits, 4 * 12);
            assert_eq!(window.visits, 12);
            for (index, x, count) in [
                (12, 900., 12),
                (1, 256., 11),
                (1, -63., 12),
                (0, -64.01, 12),
            ] {
                let old = items[index];
                items[index].position[0] = x;
                window.moved(index, &old, &items[index]);
                assert_eq!(window.get(&items, [0.; 3]).len(), count);
            }
            assert_eq!(window.visits, 12 + 11 + 12 + 12);
            assert_eq!(window.get(&items, [-0.1, 0., 0.]), &items[..12]);
            assert_eq!(window.get(&items, [800., 0., 0.]).len(), far as usize);
        }
    }
}
