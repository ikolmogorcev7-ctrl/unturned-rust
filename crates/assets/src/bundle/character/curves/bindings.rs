//! CONTENT-011 exact, conditional Animation-owner-relative curve joins.
//! SourceCurve owns each decoded path once; this module borrows paths, never
//! normalizes them, and retains no second raw path string or derived catalogue.
//! The root adapter must independently prove Animation111 component membership,
//! reverse owner linkage and selected clip PPtrs before supplying this context.
use crate::bundle::character::{
    CharacterIdentity,
    hierarchy::BoneNode,
    root_bone::joins::{JoinError, graph_fingerprint},
};
use serde::Serialize;
use std::{collections::BTreeMap, mem::size_of};

const MAX_CURVES: usize = 128;
const MAX_WORK: u64 = 65_536;
const MAX_STRING: usize = 1024;
const MAX_METADATA: usize = 2 * 1024 * 1024;
const MAX_NODES: usize = 256;
const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum CurveGroup {
    Quaternion,
    Position,
    Scale,
}

#[derive(Clone, Copy, Debug)]
pub struct CurvePathRef<'a> {
    pub group: CurveGroup,
    pub ordinal: usize,
    /// Decoded source string from the public reader, not original UTF8 bytes.
    pub raw_path: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct BindingOwnerInput<'a> {
    pub component: &'a CharacterIdentity,
    pub node: usize,
    pub game_object: &'a CharacterIdentity,
    pub transform: &'a CharacterIdentity,
    pub graph_fingerprint: &'a str,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct BindingLimits {
    pub curves: usize,
    pub work_units: u64,
}
impl Default for BindingLimits {
    fn default() -> Self {
        Self {
            curves: MAX_CURVES,
            work_units: MAX_WORK,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct BindingUsage {
    pub curves: usize,
    /// Logical operations, not CPU instructions: charged before path/segment
    /// operations and EACH direct-child name comparison (strings<=1KiB).
    pub work_units: u64,
    /// Bounded logical retention estimate; not allocator capacity or RSS.
    pub retained_metadata_bytes: usize,
}
pub struct BindingBudget {
    limits: BindingLimits,
    usage: BindingUsage,
}
impl BindingBudget {
    pub fn new(limits: BindingLimits) -> Result<Self, BindingError> {
        if limits.curves == 0
            || limits.curves > MAX_CURVES
            || limits.work_units == 0
            || limits.work_units > MAX_WORK
        {
            return Err(BindingError::Budget(
                "Invalid/excessive C011 binding limits".into(),
            ));
        }
        Ok(Self {
            limits,
            usage: BindingUsage::default(),
        })
    }
    pub fn usage(&self) -> BindingUsage {
        self.usage
    }
    fn work(&mut self, units: u64) -> Result<(), BindingError> {
        let next = self
            .usage
            .work_units
            .checked_add(units)
            .filter(|n| *n <= self.limits.work_units)
            .ok_or_else(|| {
                BindingError::Budget("C011 logical binding work cap before operation".into())
            })?;
        self.usage.work_units = next;
        Ok(())
    }
    fn retained(&mut self, bytes: usize) -> Result<(), BindingError> {
        let next = self
            .usage
            .retained_metadata_bytes
            .checked_add(bytes)
            .filter(|n| *n <= MAX_METADATA)
            .ok_or_else(|| {
                BindingError::Budget("C011 binding metadata retention cap before clone".into())
            })?;
        self.usage.retained_metadata_bytes = next;
        Ok(())
    }
    fn curves(&mut self, count: usize) -> Result<(), BindingError> {
        let next = self
            .usage
            .curves
            .checked_add(count)
            .filter(|n| *n <= self.limits.curves)
            .ok_or_else(|| {
                BindingError::Budget("C011 aggregate binding curve cap before retention".into())
            })?;
        self.usage.curves = next;
        self.retained(
            count
                .checked_mul(size_of::<CurveBinding>())
                .ok_or_else(|| BindingError::Budget("C011 binding vector size overflow".into()))?,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindingError {
    Budget(String),
    InvalidGraph(String),
    InvalidSource(String),
}
impl std::fmt::Display for BindingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Budget(s) | Self::InvalidGraph(s) | Self::InvalidSource(s) => f.write_str(s),
        }
    }
}
impl std::error::Error for BindingError {}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CurveBindingStatus {
    Resolved,
    Missing,
    Ambiguous,
    OutOfScope,
    StaleGeneration,
    Unsupported,
    WrongClass,
    OwnerMismatch,
    DuplicateCurve,
}
#[derive(Clone, Debug, Serialize)]
pub struct CurveBinding {
    pub group: CurveGroup,
    pub source_ordinal: usize,
    pub status: CurveBindingStatus,
    /// All members of a repeated (group,path) are reported, without merge or
    /// first/last-wins. Unsupported/owner errors may additionally apply.
    pub duplicate_same_group: bool,
    pub target_node: Option<usize>,
    pub target: Option<CharacterIdentity>,
    pub diagnostic: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct CurveBindingReport {
    pub graph_fingerprint: String,
    pub owner_status: CurveBindingStatus,
    pub owner_node: Option<usize>,
    pub bindings: Vec<CurveBinding>,
    /// Cumulative across all calls sharing this two-clip BindingBudget.
    pub usage: BindingUsage,
}

/// Bind one clip's paths in authored group/curve order. Use ONE BindingBudget
/// across both selected clips. Raw path retention/string budgets belong to
/// SourceCurve's shared key-capture budget; no path is cloned by this function.
/// Unsupported/missing/ambiguous/stale inputs never receive a usable index.
pub fn bind_curves(
    nodes: &[BoneNode],
    owner: BindingOwnerInput<'_>,
    paths: &[CurvePathRef<'_>],
    budget: &mut BindingBudget,
) -> Result<CurveBindingReport, BindingError> {
    if nodes.is_empty() || nodes.len() > MAX_NODES || owner.graph_fingerprint.len() > 64 {
        return Err(BindingError::Budget(
            "C011 graph/generation limits before traversal".into(),
        ));
    }
    // The existing shared fingerprint validates full graph identities, links,
    // canonical path ids, depth<=64 and finite authored TRS. Do not duplicate it.
    let generation = graph_fingerprint(nodes).map_err(|error| match error {
        JoinError::Budget(s) => BindingError::Budget(s),
        JoinError::InvalidGraph(s) => BindingError::InvalidGraph(s),
    })?;
    for identity in [owner.component, owner.game_object, owner.transform] {
        identity_limits(identity)?;
    }
    for path in paths {
        if path.raw_path.len() > MAX_STRING {
            return Err(BindingError::Budget(
                "C011 decoded source path exceeds1KiB before inspection".into(),
            ));
        }
    }
    budget.curves(paths.len())?;
    budget.retained(generation.len() + size_of::<CurveBindingReport>())?;
    let mut unknown_graph_name = false;
    for node in nodes {
        budget.work(1)?;
        if node.name.contains('\u{fffd}') {
            unknown_graph_name = true;
        }
    }
    let owner_status = if owner.graph_fingerprint != generation {
        CurveBindingStatus::StaleGeneration
    } else if owner.component.class_id != 111
        || owner.game_object.class_id != 1
        || owner.transform.class_id != 4
    {
        CurveBindingStatus::WrongClass
    } else if owner.node >= nodes.len() {
        CurveBindingStatus::OutOfScope
    } else if &nodes[owner.node].game_object != owner.game_object
        || &nodes[owner.node].transform != owner.transform
    {
        CurveBindingStatus::OwnerMismatch
    } else if unknown_graph_name {
        CurveBindingStatus::Unsupported
    } else {
        CurveBindingStatus::Resolved
    };
    // Borrowed map keys retain no decoded path copy. Each bounded ordered-map
    // operation is a logical unit; child/segment work is charged separately.
    let mut duplicates: BTreeMap<(CurveGroup, &str), usize> = BTreeMap::new();
    for path in paths {
        budget.work(1)?;
        let count = duplicates.entry((path.group, path.raw_path)).or_default();
        *count = count
            .checked_add(1)
            .ok_or_else(|| BindingError::Budget("C011 duplicate count overflow".into()))?;
    }
    let mut bindings = Vec::with_capacity(paths.len());
    for path in paths {
        budget.work(1)?;
        let duplicate = duplicates
            .get(&(path.group, path.raw_path))
            .copied()
            .unwrap_or(0)
            > 1;
        let mut binding = CurveBinding {
            group: path.group,
            source_ordinal: path.ordinal,
            status: owner_status,
            duplicate_same_group: duplicate,
            target_node: None,
            target: None,
            diagnostic: None,
        };
        if owner_status != CurveBindingStatus::Resolved {
            let diagnostic = match owner_status {
                CurveBindingStatus::StaleGeneration => {
                    "Source Animation owner graph generation differs from current graph"
                }
                CurveBindingStatus::WrongClass => {
                    "Animation owner context requires component111/GameObject1/Transform4"
                }
                CurveBindingStatus::OutOfScope => {
                    "Animation owner node is outside the current graph"
                }
                CurveBindingStatus::OwnerMismatch => {
                    "Animation owner full source identity/hash/size differs from graph"
                }
                _ => {
                    "Source graph names contain replacement U+FFFD; original UTF8 bytes are not proved"
                }
            };
            diagnostic_for(&mut binding, diagnostic, budget)?;
        } else if !supported_path(path.raw_path, budget)? || path.ordinal >= 64 {
            binding.status = CurveBindingStatus::Unsupported;
            diagnostic_for(
                &mut binding,
                "Unsupported decoded path syntax/replacement UTF8 or source-list ordinal; no normalization",
                budget,
            )?;
        } else if duplicate {
            binding.status = CurveBindingStatus::DuplicateCurve;
            diagnostic_for(
                &mut binding,
                "Repeated same-group source path; every record retained without choosing or merging",
                budget,
            )?;
        } else {
            resolve_path(nodes, owner.node, path.raw_path, &mut binding, budget)?;
        }
        bindings.push(binding);
    }
    let report = CurveBindingReport {
        graph_fingerprint: generation,
        owner_status,
        owner_node: (owner_status == CurveBindingStatus::Resolved).then_some(owner.node),
        bindings,
        usage: budget.usage(),
    };
    let mut counter = MetadataCounter(0);
    serde_json::to_writer(&mut counter, &report).map_err(|error| {
        BindingError::Budget(format!("C011 binding report publication cap: {error}"))
    })?;
    Ok(report)
}

fn resolve_path(
    nodes: &[BoneNode],
    owner: usize,
    path: &str,
    binding: &mut CurveBinding,
    budget: &mut BindingBudget,
) -> Result<(), BindingError> {
    let mut current = owner;
    let mut depth = 0usize;
    let mut segments = path.split('/');
    loop {
        // Charge BEFORE asking split for the next (<=1KiB total) source segment.
        budget.work(1)?;
        let Some(segment) = segments.next() else {
            break;
        };
        depth = depth
            .checked_add(1)
            .ok_or_else(|| BindingError::Budget("C011 curve path depth overflow".into()))?;
        if depth > MAX_DEPTH {
            binding.status = CurveBindingStatus::Unsupported;
            diagnostic_for(
                binding,
                "Decoded source path exceeds64 supported direct-child segments",
                budget,
            )?;
            return Ok(());
        }
        if segment == "." || segment == ".." {
            binding.status = CurveBindingStatus::Unsupported;
            diagnostic_for(
                binding,
                "Dot/dotdot source segments unsupported; no normalization",
                budget,
            )?;
            return Ok(());
        }
        let mut found = None;
        for &child in &nodes[current].children {
            if before_name_comparison(budget, || nodes[child].name == segment)? {
                if found.is_some() {
                    binding.status = CurveBindingStatus::Ambiguous;
                    diagnostic_for(
                        binding,
                        "Multiple direct source children match this exact case-sensitive segment",
                        budget,
                    )?;
                    return Ok(());
                }
                found = Some(child);
            }
        }
        let Some(child) = found else {
            binding.status = CurveBindingStatus::Missing;
            diagnostic_for(
                binding,
                "No direct source child matches this exact case-sensitive segment",
                budget,
            )?;
            return Ok(());
        };
        current = child;
    }
    let target = &nodes[current].transform;
    // Source graph already validates class4 and each reciprocal child link.
    // Charge retained owned strings BEFORE cloning the full target identity.
    budget.retained(
        target
            .serialized_file
            .len()
            .checked_add(target.path_id.len())
            .and_then(|n| n.checked_add(target.object_sha256.len()))
            .ok_or_else(|| {
                BindingError::Budget("C011 target identity string length overflow".into())
            })?,
    )?;
    binding.target = Some(target.clone());
    binding.target_node = Some(current);
    binding.status = CurveBindingStatus::Resolved;
    Ok(())
}
fn before_name_comparison<T>(
    budget: &mut BindingBudget,
    compare: impl FnOnce() -> T,
) -> Result<T, BindingError> {
    budget.work(1)?;
    Ok(compare())
}
fn supported_path(path: &str, budget: &mut BindingBudget) -> Result<bool, BindingError> {
    budget.work(1)?;
    let basic = !path.is_empty()
        && !path.starts_with('/')
        && !path.ends_with('/')
        && !path.contains(['\\', '\u{fffd}'])
        && !path.contains("//")
        && !path.chars().any(char::is_control);
    if !basic {
        return Ok(false);
    }
    let mut segments = path.split('/');
    let mut depth = 0;
    loop {
        budget.work(1)?;
        let Some(segment) = segments.next() else {
            break;
        };
        depth += 1;
        if depth > MAX_DEPTH || segment == "." || segment == ".." {
            return Ok(false);
        }
    }
    Ok(true)
}
fn diagnostic_for(
    binding: &mut CurveBinding,
    text: &str,
    budget: &mut BindingBudget,
) -> Result<(), BindingError> {
    if text.len() > MAX_STRING {
        return Err(BindingError::Budget(
            "C011 binding diagnostic string cap before clone".into(),
        ));
    }
    budget.retained(text.len())?;
    binding.diagnostic = Some(text.into());
    Ok(())
}
fn identity_limits(identity: &CharacterIdentity) -> Result<(), BindingError> {
    if identity.serialized_file.is_empty()
        || identity.serialized_file.len() > MAX_STRING
        || identity.path_id.len() > 20
        || identity.object_sha256.len() != 64
        || identity.object_bytes > 64 * 1024
    {
        return Err(BindingError::Budget(
            "C011 owner identity cap before retention".into(),
        ));
    }
    if identity.object_bytes == 0
        || identity.serialized_file.chars().any(char::is_control)
        || identity
            .path_id
            .parse::<i64>()
            .ok()
            .filter(|id| *id != 0)
            .is_none_or(|id| id.to_string() != identity.path_id)
        || !identity
            .object_sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
    {
        return Err(BindingError::InvalidSource(
            "Malformed exact Animation owner source identity".into(),
        ));
    }
    Ok(())
}
struct MetadataCounter(usize);
impl std::io::Write for MetadataCounter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .filter(|n| *n <= MAX_METADATA)
            .ok_or_else(|| std::io::Error::other("C011 binding metadata cap"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
