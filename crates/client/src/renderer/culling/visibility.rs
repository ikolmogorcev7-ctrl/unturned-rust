//! An owned mask, shared CPU executor and renderer-thread draw reduction.
use super::{DrawStats, Frustum, for_each_object_draw};
use crate::scene::{SceneGeometry, StaticObject};
use glam::Mat4;
use native_engine::Workers;
use std::{collections::TryReserveError, ops::Range};

const BITS: usize = u64::BITS as usize;
// A nonempty drawable has at least one triangle. No dependence on a particular
// map's object count. A future oversized input simply uses the serial path.
const WORDS: usize = (native_assets::cache::MAX_VERTICES / 3).div_ceil(BITS);
const GRAIN_WORDS: usize = 4;

// Two independent release runs, four visibility profiles. Smaller jobs
// and 2/8 workers showed regressions in the tail. Do not extrapolate to
// unmeasured pools. See GPU-074 for the selected range and retest criteria.
fn minimum_objects(workers: usize) -> usize {
    match workers {
        4 => 8192,
        _ => usize::MAX,
    }
}

#[derive(PartialEq, Eq)]
struct Key {
    revision: u64,
    matrix_bits: [u32; 16],
}

pub(crate) struct Visibility {
    cached: Option<Key>,
    #[cfg(test)]
    builds: usize,
    workers: Workers,
    words: Vec<u64>,
    minimum: usize,
}

impl Visibility {
    /// Pass simulator.executor().clone() once. All scratch storage is acquired
    /// here. No references to the scene or camera survive a draw.
    pub(crate) fn new(workers: Workers) -> Result<Self, TryReserveError> {
        let minimum = minimum_objects(workers.count());
        let mut words = Vec::new();
        words.try_reserve_exact(WORDS)?;
        words.resize(WORDS, 0);
        Ok(Self {
            workers,
            cached: None,
            #[cfg(test)]
            builds: 0,
            words,
            minimum,
        })
    }

    pub(crate) fn scratch_bytes(&self) -> usize {
        self.words.capacity() * size_of::<u64>()
    }

    /// The callback need not be Send. It runs after the CPU phase on the
    /// caller, in the same primitive order as for_each_object_draw.
    pub(crate) fn for_each_object_draw(
        &mut self,
        geometry: &SceneGeometry,
        matrix: Mat4,
        enabled: bool,
        emit: impl FnMut(Range<u32>),
    ) -> DrawStats {
        if enabled
            && let Some(objects) = geometry.static_objects()
            && (self.admits(objects.len())
                || (geometry.object_tree.is_some()
                    && objects.len().div_ceil(BITS) <= self.words.len()))
        {
            // Imported partitions are immutable. Reuse only an exact camera
            // match on the same scene revision, never an epsilon comparison.
            let key = Key {
                revision: geometry.static_revision(),
                matrix_bits: matrix.to_cols_array().map(f32::to_bits),
            };
            if self.cached.as_ref() != Some(&key) {
                let Some(frustum) = Frustum::new(matrix) else {
                    return for_each_object_draw(geometry, matrix, enabled, emit);
                };
                if let Some(tree) = &geometry.object_tree {
                    #[cfg(test)]
                    {
                        self.builds += 1;
                    }
                    tree.classify(
                        objects,
                        &frustum,
                        &mut self.words[..objects.len().div_ceil(BITS)],
                    );
                } else {
                    self.classify(objects, &frustum);
                }
                self.cached = Some(key);
            }
            return reduce(
                objects,
                geometry.floor_vertices(),
                &self.words[..objects.len().div_ceil(BITS)],
                emit,
            );
        }
        for_each_object_draw(geometry, matrix, enabled, emit)
    }

    pub(super) fn admits(&self, len: usize) -> bool {
        len >= self.minimum && len.div_ceil(BITS) <= self.words.len()
    }

    /// Retained for timing probes which explicitly size the mask.
    #[cfg(test)]
    pub(super) fn prepare_probe(&mut self) {
        self.words.resize(WORDS, 0);
    }

    #[cfg(test)]
    pub(super) fn builds(&self) -> usize {
        self.builds
    }

    /// Force a fresh classification independently of the measured policy.
    #[cfg(test)]
    pub(super) fn draw_partition(
        &mut self,
        objects: &[StaticObject],
        floor: usize,
        frustum: &Frustum,
        emit: impl FnMut(Range<u32>),
    ) -> DrawStats {
        self.classify(objects, frustum);
        reduce(
            objects,
            floor,
            &self.words[..objects.len().div_ceil(BITS)],
            emit,
        )
    }

    fn classify(&mut self, objects: &[StaticObject], frustum: &Frustum) {
        self.cached = None;
        #[cfg(test)]
        {
            self.builds += 1;
        }
        let words = &mut self.words[..objects.len().div_ceil(BITS)];
        self.workers
            .for_each_indexed(words, 2 * GRAIN_WORDS, GRAIN_WORDS, |i, word| {
                let start = i * BITS;
                let block = &objects[start..(start + BITS).min(objects.len())];
                let mut mask = 0u64;
                for (bit, object) in block.iter().enumerate() {
                    mask |= u64::from(frustum.visible(object.bounds)) << bit;
                }
                // Overwrite the entire word, including unused tail bits.
                *word = mask;
            });
    }
}

/// Consume runs of set bits in increasing index order. Runs that cross a word
/// boundary are joined before handing their vertex range to the renderer.
fn reduce(
    objects: &[StaticObject],
    floor: usize,
    words: &[u64],
    mut emit: impl FnMut(Range<u32>),
) -> DrawStats {
    let mut stats = DrawStats {
        submitted_vertices: floor,
        draw_calls: usize::from(floor != 0),
        ..DrawStats::default()
    };
    let mut pending: Option<Range<u32>> = None;
    for (i, &word) in words.iter().enumerate() {
        let mut mask = word;
        stats.submitted_objects += word.count_ones() as usize;
        while mask != 0 {
            let first = mask.trailing_zeros() as usize;
            let end = first + (mask >> first).trailing_ones() as usize;
            // end can be 64. Avoid shifting a u64 by the width of the word.
            mask = if end == BITS {
                0
            } else {
                mask & (u64::MAX << end)
            };
            let start = objects[i * BITS + first].first_vertex;
            let last = &objects[i * BITS + end - 1];
            let stop = last.first_vertex + last.vertex_count;
            stats.submitted_vertices += (stop - start) as usize;
            if let Some(previous) = &mut pending
                && previous.end == start
            {
                previous.end = stop;
                continue;
            }
            if let Some(previous) = pending.replace(start..stop) {
                emit(previous);
            }
            stats.draw_calls += 1;
        }
    }
    if let Some(previous) = pending {
        emit(previous);
    }
    stats.culled_objects = objects.len() - stats.submitted_objects;
    if let Some(last) = objects.last() {
        stats.culled_vertices =
            (last.first_vertex + last.vertex_count) as usize - stats.submitted_vertices;
    }
    stats
}
