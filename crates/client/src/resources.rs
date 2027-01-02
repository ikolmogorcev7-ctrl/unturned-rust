//! Immutable resource descriptions and a single-owner CPU cache.
//!
//! Build the registry from authenticated manifests. Keep the cache with the
//! existing loading owner, never on a playback or rendering callback. Keep
//! the returned Arc alive for each pending or active use, including uploads.
//! No global registry, independent worker, or duplicate bank is required.

mod registry;
mod resident;

pub use registry::{Entry, Key, Kind, MAX_ENTRIES, MAX_METADATA_BYTES, Registry};
pub use resident::{Cache, Stats};

#[cfg(test)]
mod profile;
#[cfg(test)]
mod tests;
