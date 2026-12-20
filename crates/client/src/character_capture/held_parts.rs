//! CPU-only, immutable models in native, right-handed hook space (metres).
//! The caller owns the joint matrix, including its separate signed scale.
//! Index/dependency authentication and path binding happen only during load.

#[path = "held_parts/cache.rs"]
pub mod cache;
#[path = "held_parts/geometry.rs"]
mod geometry;
#[path = "held_parts/install.rs"]
mod install;
#[path = "held_parts/load.rs"]
mod load;
#[path = "held_parts/manifest.rs"]
mod manifest;
#[path = "held_parts/sample.rs"]
mod sample;
#[cfg(test)]
#[path = "held_parts/tests.rs"]
mod tests;

use geometry::Model;
pub use geometry::{Material, Mesh, Part, ParticleAnchor, Texture};
use install::{CheckedClip, Mode};
pub use sample::{HeldPose, ParticlePose};
use serde::Deserialize;
use std::{fmt, path::Path, sync::Arc};

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Invalid(&'static str),
    Io(std::io::Error),
    Json(serde_json::Error),
    MissingItem(u16),
    Unavailable(Action),
    Busy,
    Stopped,
    InUse,
    CacheBudget { limit: usize, needed: usize },
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(msg) => f.write_str(msg),
            Self::Io(e) => write!(f, "held file: {e}"),
            Self::Json(e) => write!(f, "held JSON: {e}"),
            Self::MissingItem(id) => write!(f, "missing held item {id}"),
            Self::Unavailable(a) => write!(f, "unavailable held action {a:?}"),
            Self::Busy => f.write_str("held loader already has an outstanding request"),
            Self::Stopped => f.write_str("held loader stopped"),
            Self::InUse => f.write_str("held generation still in use"),
            Self::CacheBudget { limit, needed } => {
                write!(f, "held cache needs {needed} bytes, budget {limit}")
            }
        }
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

fn require(condition: bool, msg: &'static str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::Invalid(msg))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum Action {
    Rest,
    Equip,
    Use,
    Aid,
    Refill,
}
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum Hook {
    LeftHook,
    RightHook,
}

/// A physical slot can exist without being enabled for this definition.
pub struct ActionInfo {
    pub action: Action,
    pub slot: u8,
    pub enabled: bool,
    pub duration_ticks: u16,
    pub clip_path_id: i64,
    bindings: Vec<Option<u8>>,
    clip: Arc<CheckedClip>,
}

impl ActionInfo {
    /// Track order in the clip. None means a verified missing path, never root.
    pub fn bindings(&self) -> &[Option<u8>] {
        &self.bindings
    }
    pub fn track_path(&self, index: usize) -> Option<&str> {
        self.clip.path(index)
    }
}

pub struct HeldItem {
    pub id: u16,
    pub guid: String,
    pub instance_name: String,
    pub hook: Hook,
    pub inertia: bool,
    model: Arc<Model>,
    actions: Vec<ActionInfo>,
}
impl HeldItem {
    pub fn actions(&self) -> &[ActionInfo] {
        &self.actions
    }
    pub fn action(&self, action: Action) -> Option<&ActionInfo> {
        self.actions
            .iter()
            .find(|a| a.action == action && a.enabled)
    }
    pub fn particle_anchor(&self) -> Option<&ParticleAnchor> {
        self.model.anchor.as_deref()
    }
    pub fn parts(&self) -> &[Part] {
        &self.model.parts
    }
    pub fn vertex_count(&self) -> usize {
        self.model.vertex_count
    }
    pub fn node_name(&self, index: usize) -> Option<&str> {
        self.model.nodes.get(index).map(|n| {
            if index == 0 {
                self.instance_name.as_str()
            } else {
                n.name.as_str()
            }
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    /// Charged capacities and shared objects (including Arc counters), excluding allocator metadata.
    pub retained_bytes: usize,
    pub files: usize,
    pub bytes_read: usize,
    pub largest_read: usize,
    pub meshes: usize,
    pub textures: usize,
    pub materials: usize,
    pub models: usize,
    pub clips: usize,
}

pub struct HeldBank {
    items: Vec<HeldItem>,
    usage: Usage,
}

impl HeldBank {
    /// Read a stable directory. None requests the complete graph, Some a nonempty
    /// set of IDs and their dependencies. Obtain the digest outside the package.
    pub fn load(index: &Path, sha256: &str, ids: Option<&[u16]>) -> Result<Self> {
        load::load(index, sha256, ids, Mode::Playback)
    }

    /// Check all selected dependencies and bindings, keeping only Rest
    /// available for sampling. Animated poses require a playback lease.
    #[cfg(test)]
    pub(crate) fn for_install(index: &Path, sha256: &str, ids: &[u16]) -> Result<Self> {
        load::load(index, sha256, Some(ids), Mode::Install)
    }
    pub fn items(&self) -> &[HeldItem] {
        &self.items
    }
    pub fn item(&self, id: u16) -> Option<&HeldItem> {
        self.items
            .binary_search_by_key(&id, |x| x.id)
            .ok()
            .map(|k| &self.items[k])
    }
    /// Convenience path for an inventory that only retains a definition ID.
    pub fn sample(&self, id: u16, action: Action, tick60: f64, out: &mut [[f32; 3]]) -> Result<()> {
        self.item(id)
            .ok_or(Error::MissingItem(id))?
            .sample(action, tick60, out)
    }
    pub fn usage(&self) -> Usage {
        self.usage
    }
}
