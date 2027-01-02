//! A single owned Rayon pool for independent CPU phases.
//! A phase ends before its caller can publish results or reuse the slice.
use rayon::prelude::*;
use std::sync::Arc;

/// Cloning this handle shares worker threads. It never uses the global pool.
#[derive(Clone)]
pub struct Workers(Arc<rayon::ThreadPool>);

impl Workers {
    pub fn new(count: usize) -> Result<Self, rayon::ThreadPoolBuildError> {
        let count = if count == 0 {
            std::thread::available_parallelism().map_or(1, usize::from)
        } else {
            count
        };
        rayon::ThreadPoolBuilder::new()
            .num_threads(count)
            .thread_name(|index| format!("simulation-{index}"))
            .build()
            .map(|pool| Self(Arc::new(pool)))
    }

    pub fn count(&self) -> usize {
        self.0.current_num_threads()
    }

    /// The caller sets both thresholds from the workload's crossover measurements.
    /// No pool handoff if a second chunk cannot be formed. No per-item allocations.
    pub fn for_each_indexed<T: Send>(
        &self,
        output: &mut [T],
        threshold: usize,
        grain: usize,
        visit: impl Fn(usize, &mut T) + Sync + Send,
    ) {
        let grain = grain.max(1);
        if self.count() == 1 || output.len() < threshold || output.len() / grain < 2 {
            for (i, dst) in output.iter_mut().enumerate() {
                visit(i, dst);
            }
            return;
        }
        self.0.install(|| {
            output
                .par_iter_mut()
                .enumerate()
                .with_min_len(grain)
                .for_each(|(i, dst)| visit(i, dst));
        });
    }

    pub(crate) fn install<R: Send>(&self, f: impl FnOnce() -> R + Send) -> R {
        self.0.install(f)
    }

    #[cfg(test)]
    pub(crate) fn broadcast<T: Send>(
        &self,
        f: impl Fn(rayon::BroadcastContext<'_>) -> T + Sync,
    ) -> Vec<T> {
        self.0.broadcast(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::current;

    #[test]
    fn small_phases_and_one_worker_stay_on_the_caller() {
        let caller = current().id();
        for (threads, threshold, grain) in [(1, 0, 1), (2, 33, 1), (2, 0, 17), (2, 0, usize::MAX)] {
            Workers::new(threads).unwrap().for_each_indexed(
                &mut [0; 32],
                threshold,
                grain,
                |_, _| {
                    assert_eq!(current().id(), caller);
                },
            );
        }
    }

    #[test]
    fn shared_workers_publish_each_index_once_even_after_original_handle_drops() {
        for threads in [1, 2, 4, 8] {
            let workers = Workers::new(threads).unwrap();
            let client = workers.clone();
            assert!(Arc::ptr_eq(&workers.0, &client.0));
            drop(workers);
            let mut out = vec![0; 8193];
            client.for_each_indexed(&mut out, 64, 16, |i, p| *p += i + 1);
            assert!(out.into_iter().eq(1..=8193));
        }
    }
}
