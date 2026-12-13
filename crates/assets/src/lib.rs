//! Shared, GPU-independent import and native preview-cache contracts.
#[cfg(feature = "import-bundles")]
pub mod audio_inventory;
#[cfg(feature = "import-bundles")]
pub mod bundle;
pub mod cache;
pub mod character_surface;
pub mod character_uv;
pub mod dependency_graph;
pub mod import_map;
#[cfg(feature = "import-bundles")]
pub mod material_audit;
#[cfg(feature = "import-bundles")]
pub mod preview;
pub mod registry;
pub mod rig_source;
pub mod source;
mod source_io;
#[cfg(feature = "import-bundles")]
pub mod surface_import;
#[cfg(feature = "import-bundles")]
pub mod surface_witness;
pub mod terrain_effective;
pub mod terrain_surfaces;
pub mod tutorial;
pub mod uv_producer;
pub mod uv_stream;
pub mod workshop;
