//! Immutable source rig admission, independent of engine, window and decoder.
//! This is in-memory source data, not a persistence schema or an evaluated pose.
//! Only the live import adapter can construct it. Authored defaults are NOT a
//! bind pose; source renderer frame and animation are not supplied. The paired
//! live reader also retains immutable C012 geometry alongside the descriptor.
#[cfg(feature = "import-bundles")]
pub mod from_audit;
#[cfg(feature = "import-bundles")]
pub mod position_cache;
#[cfg(feature = "import-bundles")]
pub mod position_cache_io;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectIdentity {
    pub serialized_file: String,
    pub path_id: i64,
    pub class_id: i32,
    pub object_bytes: u64,
    pub object_sha256: [u8; 32],
}

#[derive(Clone, Debug)]
pub struct SourceNode {
    pub transform: ObjectIdentity,
    pub owner: ObjectIdentity,
    pub parent: Option<usize>,
    /// Original Unity local values, BEFORE reflection and runtime initialization.
    pub translation: [f32; 3],
    pub rotation_xyzw: [f32; 4],
    pub scale: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct SourceBinding {
    pub renderer: ObjectIdentity,
    pub mesh: ObjectIdentity,
    pub renderer_node: usize,
    /// Source provenance only, never the skinning coordinate frame.
    pub root_bone_node: usize,
    pub palette_nodes: Vec<usize>,
    /// Exact authored f32, proved e00,e01,...,e33 row-major serialization.
    /// Do not recompute these from the serialized node defaults.
    pub bind_rows: Vec<[f32; 16]>,
}

#[derive(Debug)]
pub struct SourceRig {
    graph_generation: [u8; 32],
    content_generation: [u8; 32],
    nodes: Vec<SourceNode>,
    bindings: Vec<SourceBinding>,
}
impl SourceRig {
    /// Content digest is an evidence key, not runtime instance/Arc identity.
    pub fn content_generation(&self) -> &[u8; 32] {
        &self.content_generation
    }
    pub fn graph_generation(&self) -> &[u8; 32] {
        &self.graph_generation
    }
    pub fn nodes(&self) -> &[SourceNode] {
        &self.nodes
    }
    pub fn bindings(&self) -> &[SourceBinding] {
        &self.bindings
    }
}
