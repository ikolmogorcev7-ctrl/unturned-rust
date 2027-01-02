use super::{
    Action, ActionInfo, CheckedClip, Error, HeldBank, HeldItem, Mode, Result, Usage,
    geometry::{Material, Mesh, Model, Texture},
    manifest::{self, FileRef, Index, Item, Table, bounded, label},
    require,
    sample::Clip,
};
use native_assets::source::sha256;
use serde::de::DeserializeOwned;
use std::{
    fs::{self, File},
    io::Read,
    mem::size_of,
    path::{Path, PathBuf},
    sync::Arc,
};

const FILE_LIMIT: usize = 1 << 20;
const PACKAGE_LIMIT: usize = 64 << 20;
pub(super) const RETAINED_LIMIT: usize = 32 << 20;

// Count unique buffers (including spare capacity) once, before publishing
// anything. Include LOD1-only dependencies conservatively even after eviction.
pub(super) struct Budget(pub usize, pub Option<usize>);
impl Budget {
    pub fn check(&self, bytes: usize) -> Result<()> {
        if let Some(limit) = self.1 {
            let needed = self.0.saturating_add(bytes);
            if needed > limit {
                return Err(Error::CacheBudget { limit, needed });
            }
        }
        require(bytes <= RETAINED_LIMIT - self.0, "held resident limit")
    }
    pub fn charge(&mut self, bytes: usize) -> Result<()> {
        self.check(bytes)?;
        self.0 += bytes;
        Ok(())
    }
    pub fn vec<T>(&mut self, v: &Vec<T>) -> Result<()> {
        self.charge(
            v.capacity()
                .checked_mul(size_of::<T>())
                .ok_or(Error::Invalid("held buffer size"))?,
        )
    }
    pub fn reserve<T>(&mut self, count: usize) -> Result<Vec<T>> {
        let bytes = count
            .checked_mul(size_of::<T>())
            .ok_or(Error::Invalid("held capacity"))?;
        self.check(bytes)?;
        let v = allocate(count)?;
        self.vec(&v)?;
        Ok(v)
    }
    pub fn shared<T>(&mut self, v: T) -> Result<Arc<T>> {
        self.charge(size_of::<T>() + 2 * size_of::<usize>())?;
        Ok(Arc::new(v))
    }
}
pub(super) fn allocate<T>(count: usize) -> Result<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(count)
        .map_err(|_| Error::Invalid("held allocation"))?;
    Ok(v)
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
fn pid(s: &str) -> Result<i64> {
    let id = s
        .parse::<i64>()
        .map_err(|_| Error::Invalid("held PathID"))?;
    require(id != 0 && id.to_string() == s, "held PathID spelling")?;
    Ok(id)
}
pub(super) fn lookup<'a, T>(t: &'a Table<T>, key: &str) -> Result<(usize, &'a T)> {
    let n =
        t.0.binary_search_by(|(g, _)| g.as_str().cmp(key))
            .map_err(|_| Error::Invalid("unknown held reference"))?;
    Ok((n, &t.0[n].1))
}
fn preflight(h: &Index, index_len: usize) -> Result<()> {
    require(
        h.schema == 1 && h.tick_rate == 60 && hex(&h.catalog_sha256, 64) && !h.items.is_empty(),
        "held header",
    )?;
    let mut total = index_len;
    let mut account = |n| {
        require(
            (1..=FILE_LIMIT).contains(&n) && n <= PACKAGE_LIMIT - total,
            "held file budget",
        )?;
        total += n;
        Ok::<(), Error>(())
    };
    for (group, table) in [
        ("models", &h.models),
        ("meshes", &h.meshes),
        ("clips", &h.clips),
    ] {
        for (k, f) in &table.0 {
            account(f.bytes)?;
            require(
                f.file == format!("{group}/{k}.json")
                    && hex(&f.sha256, 64)
                    && hex(&f.source_sha256, 64),
                "held file metadata",
            )?;
            if group == "clips" {
                pid(k)?;
                require(
                    f.guid.as_ref().is_some_and(|s| hex(s, 32)) && f.path_id.is_none(),
                    "held clip identity",
                )?;
            } else {
                require(hex(k, 32) && f.guid.is_none(), "held resource identity")?;
                if group == "models" {
                    pid(f
                        .path_id
                        .as_deref()
                        .ok_or(Error::Invalid("held model PathID"))?)?;
                } else {
                    require(f.path_id.is_none(), "held mesh identity")?;
                }
            }
        }
    }
    for (g, t) in &h.textures.0 {
        account(t.bytes)?;
        require(
            hex(g, 32)
                && t.file == format!("textures/{g}.rgba")
                && hex(&t.sha256, 64)
                && hex(&t.source_sha256, 64)
                && (1..=256).contains(&t.width)
                && (1..=256).contains(&t.height)
                && t.width * t.height * 4 == t.bytes
                && t.mip <= 1
                && t.srgb <= 1
                && t.filter <= 1
                && t.wrap_u <= 1
                && t.wrap_v <= 1,
            "held texture metadata",
        )?;
    }
    for (g, m) in &h.materials.0 {
        require(
            hex(g, 32)
                && hex(&m.source_sha256, 64)
                && m.texture
                    .as_deref()
                    .is_none_or(|t| h.textures.find(t).is_some())
                && m.color.iter().all(|v| (0.0..=1.0).contains(v))
                && bounded(&m.offset, 1024.)
                && bounded(&m.scale, 1024.)
                && m.mode <= 1
                && (0.0..=1.0).contains(&m.cutoff)
                && !m.shader.is_empty()
                && m.shader.len() <= 256
                && m.forward.as_ref().is_none_or(|f| f.applies_to(m)),
            "held surface",
        )?;
    }
    let mut guids = allocate(h.items.len())?;
    for (i, item) in h.items.iter().enumerate() {
        require(
            item.id != 0
                && hex(&item.guid, 32)
                && label(&item.r#type)
                && matches!(item.kind.as_str(), "Item" | "Equipable")
                && label(&item.instance_name)
                && hex(&item.animation_source, 32)
                && h.models.find(&item.model).is_some()
                && (i == 0 || h.items[i - 1].id != item.id),
            "held identity",
        )?;
        guids.push(item.guid.as_str());
        pid(&item.animation_path_id)?;
        for (j, a) in item.actions.iter().enumerate() {
            require(
                usize::from(a.slot) == j
                    && a.name != Action::Rest
                    && !item.actions[..j].iter().any(|b| a.name == b.name)
                    && h.clips.find(&a.clip).is_some()
                    && a.duration_ticks > 0
                    && a.duration_ticks.is_multiple_of(2)
                    && usize::from(a.duration_ticks) / 2 < manifest::KEYS,
                "held action",
            )?;
        }
    }
    guids.sort_unstable();
    require(!guids.windows(2).any(|p| p[0] == p[1]), "held identity")
}
fn metadata(path: &Path, dir: bool) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    require(
        if dir { meta.is_dir() } else { meta.is_file() },
        "held path type",
    )?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        require(meta.file_attributes() & 0x400 == 0, "held reparse point")?;
    }
    Ok(meta)
}
fn authenticated(path: &Path, len: usize, hash: &str, usage: &mut Usage) -> Result<Vec<u8>> {
    require(
        (1..=FILE_LIMIT).contains(&len) && len <= PACKAGE_LIMIT - usage.bytes_read && hex(hash, 64),
        "held read budget or hash",
    )?;
    require(
        metadata(path, false)?.len() == len as u64,
        "held file length",
    )?;
    let mut f = File::open(path)?;
    usage.largest_read = usage.largest_read.max(len);
    let mut bytes = allocate(len)?;
    bytes.resize(len, 0);
    f.read_exact(&mut bytes)?;
    require(
        f.read(&mut [0])? == 0 && sha256(&bytes) == hash,
        "held checksum or trailing data",
    )?;
    usage.files += 1;
    usage.bytes_read += len;
    Ok(bytes)
}
pub(super) fn read(
    root: &Path,
    file: &str,
    len: usize,
    hash: &str,
    usage: &mut Usage,
) -> Result<Vec<u8>> {
    // Only the two canonical components produced by preflight are accepted.
    let p = root.join(file);
    metadata(p.parent().ok_or(Error::Invalid("held folder"))?, true)?;
    require(
        p.canonicalize()?.starts_with(root),
        "held dependency escape",
    )?;
    authenticated(&p, len, hash, usage)
}

type Cache<T> = Vec<Option<Arc<T>>>;
fn cache<T>(n: usize) -> Result<Vec<Option<T>>> {
    let mut v = allocate(n)?;
    v.resize_with(n, || None);
    Ok(v)
}
// The index and all five tables have exactly one owner per generation.
// A one-shot bank and a streaming cache run the same preflight and decoder.
pub(super) struct Catalog {
    pub index: Index,
    pub root: PathBuf,
    pub usage: Usage,
}
impl Catalog {
    pub fn open(path: &Path, hash: &str) -> Result<Self> {
        require(
            path.file_name().is_some_and(|s| s == "held.json"),
            "held index name",
        )?;
        let len = usize::try_from(metadata(path, false)?.len())
            .map_err(|_| Error::Invalid("held index size"))?;
        let mut usage = Usage::default();
        let bytes = authenticated(path, len, hash, &mut usage)?;
        let mut index: Index = serde_json::from_slice(&bytes)?;
        drop(bytes);
        index.items.0.sort_unstable_by_key(|i| i.id);
        preflight(&index, len)?;
        let root = path
            .canonicalize()?
            .parent()
            .ok_or(Error::Invalid("held root"))?
            .to_owned();
        Ok(Self { index, root, usage })
    }
}

pub(super) struct Pool {
    pub meshes: Cache<Mesh>,
    pub materials: Cache<Material>,
    pub textures: Cache<Texture>,
    pub models: Cache<Model>,
    // Store the original capacity charge, without revisiting animation keys.
    pub clips: Vec<Option<(Arc<CheckedClip>, usize)>>,
}
impl Pool {
    pub fn new(h: &Index) -> Result<Self> {
        Ok(Self {
            models: cache(h.models.0.len())?,
            meshes: cache(h.meshes.0.len())?,
            materials: cache(h.materials.0.len())?,
            textures: cache(h.textures.0.len())?,
            clips: cache(h.clips.0.len())?,
        })
    }

    pub fn loader<'a>(&'a mut self, catalog: &'a Catalog) -> Loader<'a> {
        Loader {
            index: &catalog.index,
            root: &catalog.root,
            usage: Usage::default(),
            budget: Budget(0, None),
            models: &mut self.models,
            meshes: &mut self.meshes,
            materials: &mut self.materials,
            textures: &mut self.textures,
            clips: &mut self.clips,
            decodes: 0,
            mode: Mode::Playback,
            released: 0,
        }
    }
}

pub(super) struct Loader<'a> {
    pub index: &'a Index,
    pub root: &'a Path,
    pub budget: Budget,
    pub usage: Usage,
    pub decodes: usize,
    pub meshes: &'a mut Cache<Mesh>,
    pub materials: &'a mut Cache<Material>,
    pub textures: &'a mut Cache<Texture>,
    pub models: &'a mut Cache<Model>,
    clips: &'a mut Vec<Option<(Arc<CheckedClip>, usize)>>,
    mode: Mode,
    released: usize,
}

impl Loader<'_> {
    pub fn decode<T: DeserializeOwned>(&mut self, f: &FileRef) -> Result<T> {
        let bytes = read(self.root, &f.file, f.bytes, &f.sha256, &mut self.usage)?;
        self.decodes += 1;
        Ok(serde_json::from_slice(&bytes)?)
    }
    fn clip(&mut self, key: &str) -> Result<Arc<CheckedClip>> {
        let (j, f) = lookup(&self.index.clips, key)?;
        if let Some((c, _)) = &self.clips[j] {
            return Ok(c.clone());
        }
        let start = self.budget.0;
        let clip: Clip = self.decode(f)?;
        clip.check(&mut self.budget)?;
        // Preserve the full graph's admission limit, even when keys are
        // released. Only the retained cost is reduced, once per pool slot.
        let (clip, released) = CheckedClip::retain(clip, self.mode, self.budget.0 - start)?;
        let clip = self.budget.shared(clip)?;
        self.released += released;
        self.clips[j] = Some((clip.clone(), self.budget.0 - start - released));
        Ok(clip)
    }
    pub fn item(&mut self, i: &Item) -> Result<HeldItem> {
        let model = self.model(&i.model)?;
        require(model.nodes[0].name == i.kind, "held prefab kind")?;
        let mut actions = self.budget.reserve(i.actions.len())?;
        for s in i.actions.iter() {
            let clip = self.clip(&s.clip)?;
            require(
                clip.identity() == (s.name, s.duration_ticks, s.bindings.len()),
                "held action mismatch",
            )?;
            let mut bindings = self.budget.reserve(s.bindings.len())?;
            for (k, &v) in s.bindings.iter().enumerate() {
                let path = clip.path(k).ok_or(Error::Invalid("held track index"))?;
                require(model.resolve(i, path)? == v, "held binding mismatch")?;
                bindings.push(v);
            }
            actions.push(ActionInfo {
                action: s.name,
                slot: s.slot,
                enabled: s.enabled,
                duration_ticks: s.duration_ticks,
                clip_path_id: pid(&s.clip)?,
                bindings,
                clip,
            });
        }
        self.budget.charge(i.guid.len() + i.instance_name.len())?;
        Ok(HeldItem {
            id: i.id,
            guid: i.guid.clone(),
            instance_name: i.instance_name.clone(),
            hook: i.hook,
            inertia: i.inertia,
            model,
            actions,
        })
    }
}
fn used<T>(cache: &[Option<T>]) -> usize {
    cache.iter().flatten().count()
}

pub(super) fn load(index: &Path, hash: &str, ids: Option<&[u16]>, mode: Mode) -> Result<HeldBank> {
    Ok(graph(index, hash, ids, mode, [None; 2])?.0)
}

/// Retain the checked index and its unique dependency slots for the streaming
/// handoff. Ordinary callers drop these two values when returning the bank.
pub(super) fn graph(
    index: &Path,
    hash: &str,
    ids: Option<&[u16]>,
    mode: Mode,
    hints: [Option<u16>; 2],
) -> Result<(HeldBank, Catalog, Pool)> {
    if let Some(ids) = ids {
        require(
            !ids.is_empty() && ids.len() <= manifest::ITEMS,
            "held selection",
        )?;
    }
    let catalog = Catalog::open(index, hash)?;
    let h = &catalog.index;
    let mut selected = allocate(ids.map_or(h.items.len(), <[u16]>::len))?;
    if let Some(ids) = ids {
        for &id in ids {
            let at = h
                .items
                .binary_search_by_key(&id, |item| item.id)
                .map_err(|_| Error::MissingItem(id))?;
            selected.push(at);
        }
        selected.sort_unstable();
        require(!selected.windows(2).any(|p| p[0] == p[1]), "held selection")?;
    } else {
        selected.extend(0..h.items.len());
    }
    let mut pool = Pool::new(h)?;
    let mut l = pool.loader(&catalog);
    l.usage = catalog.usage;
    l.budget.charge(size_of::<HeldBank>())?;
    let mut items = l.budget.reserve(selected.len())?;
    // Visit hints first. Shared clips must enter the pool with keys even
    // when an unhinted model has a smaller ID. Always bind each model anew.
    for warm in [true, false] {
        l.mode = if warm { Mode::Playback } else { mode };
        for &idx in &selected {
            let item = &h.items[idx];
            if hints.contains(&Some(item.id)) == warm {
                items.push(l.item(item)?);
            }
        }
    }
    items.sort_unstable_by_key(|i| i.id);
    let mut usage = l.usage;
    usage.retained_bytes = l.budget.0 - l.released;
    usage.models = used(l.models);
    usage.meshes = used(l.meshes);
    usage.materials = used(l.materials);
    usage.textures = used(l.textures);
    usage.clips = used(l.clips);
    if ids.is_none() {
        require(
            usage.models == l.models.len()
                && usage.meshes == l.meshes.len()
                && usage.materials == l.materials.len()
                && usage.textures == l.textures.len()
                && usage.clips == l.clips.len(),
            "orphan held resource",
        )?;
    }
    Ok((HeldBank { items, usage }, catalog, pool))
}

#[test]
fn budget_checks_precede_reservation_and_count_capacity() {
    let mut budget = Budget(RETAINED_LIMIT - 16, None);
    assert!(budget.reserve::<u64>(3).is_err());
    assert!(budget.reserve::<u64>(usize::MAX).is_err());
    let unused = budget.reserve::<u64>(2).unwrap();
    assert!(unused.is_empty());
    assert_eq!(budget.0, RETAINED_LIMIT);
    assert!(budget.shared(0_u8).is_err());
    assert!(budget.charge(usize::MAX).is_err());
}
