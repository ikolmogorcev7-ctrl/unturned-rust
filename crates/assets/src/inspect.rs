//! Bound the heap retained between inspection batches independently of input file size.
use super::{Path, PathBuf, Record, io};
use rayon::prelude::*;

pub(super) const MAX_RETAINED: usize = 64 * 1024 * 1024;
const MAX_BATCH: usize = 4;

impl Record {
    fn retained(&self) -> usize {
        let optional = [
            &self.asset_type,
            &self.id,
            &self.guid,
            &self.name,
            &self.sha256,
            &self.canonical_guid,
        ];
        let lists = [&self.diagnostics, &self.bundle_references];
        // Include room for conflict paths and normalized keys in the GUID index.
        self.path.capacity()
            + optional
                .into_iter()
                .flatten()
                .map(String::capacity)
                .sum::<usize>()
            + lists
                .into_iter()
                .map(|v| {
                    v.capacity() * size_of::<String>()
                        + v.iter().map(String::capacity).sum::<usize>()
                })
                .sum::<usize>()
            + self
                .canonical_guid
                .as_ref()
                .map_or(0, |key| key.len() + self.path.len())
    }
}

/// Keep parallel work small even on hosts with many cores. Admission is in
/// sorted path order, and a failed batch cannot start the next one.
pub(super) fn records(
    pool: &rayon::ThreadPool,
    files: &[PathBuf],
    limit: usize,
    inspect: impl Fn(&Path) -> Record + Sync,
) -> io::Result<Vec<Record>> {
    let mut records = Vec::with_capacity(files.len());
    let mut left = limit;
    pool.install(|| {
        for group in files.chunks(pool.current_num_threads().min(MAX_BATCH)) {
            let batch:Vec<_>=group.par_iter().map(|p| inspect(p)).collect();
            for record in batch {
                left=left.checked_sub(record.retained()).ok_or_else(||io::Error::other(format!(
                    "Inspection metadata exceeds retained budget of {limit} bytes at {}. Select a smaller directory",record.path
                )))?;
                records.push(record);
            }
        }
        Ok(records)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn large_names_stop_later_reads_and_containers_do_not_pay_for_streamed_content() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let files: Vec<_> = (0..24)
            .map(|i| {
                let p = root.join(format!("{i:02}.dat"));
                fs::write(&p, format!("Name {}\n", "z".repeat(4096))).unwrap();
                p
            })
            .collect();
        let binary = root.join("sample.masterbundle");
        fs::write(&binary, vec![42; 128 * 1024]).unwrap();
        let mut reference = None;
        for n in [1, 4] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(n)
                .build()
                .unwrap();
            let visits = AtomicUsize::new(0);
            let inspect = |p: &Path| {
                visits.fetch_add(1, Ordering::Relaxed);
                crate::inspect_file(p, root)
            };
            let Err(error) = records(&pool, &files, 9000, inspect) else {
                panic!("retained limit ignored")
            };
            assert!(error.to_string().contains("02.dat"), "{error}");
            assert!(visits.load(Ordering::Relaxed) <= 4);
            let full = records(&pool, &files, MAX_RETAINED, inspect).unwrap();
            let mut output = Vec::new();
            serde_json::to_writer_pretty(&mut output, &full).unwrap();
            assert_eq!(output, serde_json::to_vec_pretty(&full).unwrap());
            if let Some(previous) = reference.replace(output.clone()) {
                assert_eq!(previous, output);
            }
            let container = records(&pool, std::slice::from_ref(&binary), 1024, inspect).unwrap();
            assert_eq!(container[0].bytes, 128 * 1024);
            assert!(container[0].sha256.is_some());
        }
    }
}
