//! Optional, authenticated GPU-059 channels for one HeldUpload selection.
//! Read only during installation. Keep the page, rectangles and numeric addresses
//! together. A replacement is published by the caller only after success.
use super::{
    held_mips::{MAX_PACK_BYTES, MipRecord},
    held_parts::{Action, HeldBank},
    held_upload::HeldUpload,
};
use native_assets::source::sha256;
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use std::{
    fmt, fs,
    io::{self, Read},
    mem::size_of,
    path::Path,
};

#[cfg(test)]
#[path = "held_channels/tests.rs"]
mod tests;

pub const SAMPLE_WGSL: &str = include_str!("held_channels/sample.wgsl");

// Same maximum image axis / page as GPU-054. V1 shares one base chain.
// Limits also bound validation on sparsely populated or unselected bundles.
const PAGE: usize = 512;
const MAP_BYTES: usize = PAGE * PAGE * 4;
const MAX_MAPS: usize = 16;
const MAX_BINDINGS: usize = 64;
const INDEX_BYTES: usize = 128 << 10;
const COVERAGE_BYTES: usize = 512 << 10;
const RECEIPT_BYTES: usize = 4096;
const MAX_RETAINED: usize = MAP_BYTES + (32 << 10);
const METAL: u32 = 1;
const EMISSION: u32 = 2;
const POINT: u32 = 59; // GPU-053 textured, sRGB, Clamp U/V, mip chain
const BILINEAR: u32 = POINT | 4;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Json(serde_json::Error),
    Path,
    Limit,
    Digest,
    Generation,
    Layout,
    Profile,
    Binding,
    Sample,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "held channels: {self:?}")
    }
}
impl std::error::Error for Error {}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
type Result<T> = std::result::Result<T, Error>;
fn check(ok: bool, err: Error) -> Result<()> {
    if ok { Ok(()) } else { Err(err) }
}

/// Trusted profile pins of the inputs used for HeldBank and HeldUpload.
/// Borrow the original GPU-054 bytes only during installation.
#[derive(Clone, Copy)]
pub struct Generation<'a> {
    pub held_sha256: &'a str,
    pub levels_sha256: &'a str,
    pub levels: &'a [u8],
}

/// Identity supplied by the actual placed model, in caller slot order.
/// A preview or dropped object must not be submitted as a placed instance.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Placed<'a> {
    pub asset: &'a str,
    pub model: &'a str,
    pub path: &'a str,
    pub mesh: &'a str,
    pub material: &'a str,
    pub source_sha256: &'a str,
    pub main_level0_sha256: &'a str,
}

fn reserve<T>(n: usize) -> Result<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Error::Limit)?;
    check(v.capacity() <= n, Error::Limit)?;
    Ok(v)
}

// Borrow even identifiers and paths from authenticated buffers. Reject duplicate
// keys, escaped strings and excessive cardinalities before growing past the bound.
#[derive(Debug, PartialEq)]
struct List<T, const N: usize>(Vec<T>);
impl<T, const N: usize> std::ops::Deref for List<T, N> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}
impl<T, const N: usize> List<T, N> {
    fn add<E: de::Error>(&mut self, t: T) -> std::result::Result<(), E> {
        let v = &mut self.0;
        if v.len() >= N {
            return Err(E::custom("channel count"));
        }
        if v.len() == v.capacity() {
            v.try_reserve_exact(v.len().max(1).min(N - v.len()))
                .map_err(E::custom)?;
            if v.capacity() > N {
                return Err(E::custom("channel capacity"));
            }
        }
        v.push(t);
        Ok(())
    }
}
impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for List<T, N> {
    type Value = Self;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "up to {N} entries")
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut a: A) -> std::result::Result<Self, A::Error> {
        while let Some(t) = a.next_element()? {
            self.add(t)?
        }
        Ok(self)
    }
}
impl<'de, T: Deserialize<'de>, const N: usize> Deserialize<'de> for List<T, N> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_seq(List(Vec::new()))
    }
}
struct Table<'a, T, const N: usize>(List<(&'a str, T), N>);
impl<'de: 'a, 'a, T: Deserialize<'de>, const N: usize> Visitor<'de> for Table<'a, T, N> {
    type Value = Self;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "up to {N} keys")
    }
    fn visit_map<A: MapAccess<'de>>(mut self, mut a: A) -> std::result::Result<Self, A::Error> {
        while let Some(k) = a.next_key::<&str>()? {
            if k.len() > 32 || self.0.len() == N {
                return Err(de::Error::custom("channel table"));
            }
            self.0.add((k, a.next_value()?))?;
        }
        self.0.0.sort_unstable_by_key(|x| x.0);
        if self.0.windows(2).any(|p| p[0].0 == p[1].0) {
            return Err(de::Error::custom("duplicate channel key"));
        }
        Ok(self)
    }
}
impl<'de: 'a, 'a, T: Deserialize<'de>, const N: usize> Deserialize<'de> for Table<'a, T, N> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_map(Table(List(Vec::new())))
    }
}
impl<T, const N: usize> Table<'_, T, N> {
    fn get(&self, key: &str) -> Result<&T> {
        self.0
            .binary_search_by(|x| x.0.cmp(key))
            .map(|i| &self.0[i].1)
            .map_err(|_| Error::Binding)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRef<'a> {
    bytes: usize,
    sha256: &'a str,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt<'a> {
    #[serde(borrow, rename = "index.json")]
    index: FileRef<'a>,
    #[serde(rename = "coverage.json")]
    coverage: FileRef<'a>,
    #[serde(rename = "maps.bin")]
    maps: FileRef<'a>,
    #[serde(rename = "controls.json")]
    controls: FileRef<'a>,
}
#[derive(Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Slot<'a> {
    name: Action,
    enabled: bool,
    slot: u8,
    duration_ticks: u16,
    clip: &'a str,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link<'a> {
    material: &'a str,
    mesh: &'a str,
    path: &'a str,
    lod: u8,
    node: u8,
    renderer: &'a str,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item<'a> {
    asset: &'a str,
    model: &'a str,
    root: &'a str,
    source: &'a str,
    links: List<Link<'a>, 64>,
    actions: List<Slot<'a>, 4>,
}
#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Color {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}
impl Color {
    fn rgb(&self) -> [f32; 3] {
        [self.r, self.g, self.b]
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Material<'a> {
    id: &'a str,
    shader_id: &'a str,
    source_sha256: &'a str,
    main: &'a str,
    keys: List<&'a str, 4>,
    extra: Table<'a, &'a str, 1>,
    #[serde(rename = "emissionStored")]
    emission: Color,
    #[serde(rename = "specularStored")]
    specular: Color,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Coverage<'a> {
    #[serde(borrow)]
    items: Table<'a, Item<'a>, 512>,
    materials: Table<'a, Material<'a>, 1024>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Role {
    Held,
    Placed,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Binding<'a> {
    role: Role,
    item: u16,
    asset: &'a str,
    model: &'a str,
    mesh: &'a str,
    mesh_id: &'a str,
    root: &'a str,
    renderer: &'a str,
    path: &'a str,
    prefab: &'a str,
    lod: u8,
    threshold: f32,
    material: &'a str,
    material_id: &'a str,
    source: &'a str,
    cab_material: &'a str,
    shader_id: &'a str,
    shader_sha: &'a str,
    property: &'a str,
    keywords: [&'a str; 2],
    map: usize,
    actions: List<Slot<'a>, 4>,
    condition: &'a str,
    read_in: List<&'a str, 3>,
    cutoff: f32,
    gloss_scale: f32,
    glossiness: f32,
    uv_source: &'a str,
    emission_stored: Color,
    specular_stored: Color,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    #[serde(rename = "m_Aniso")]
    aniso: i32,
    #[serde(rename = "m_FilterMode")]
    filter: u8,
    #[serde(rename = "m_MipBias")]
    bias: f32,
    #[serde(rename = "m_WrapU")]
    u: u8,
    #[serde(rename = "m_WrapV")]
    v: u8,
    #[serde(rename = "m_WrapW")]
    w: u8,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Level<'a> {
    level: usize,
    width: usize,
    height: usize,
    offset: usize,
    bytes: usize,
    sha256: &'a str,
    #[serde(rename = "resS")]
    stream: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Image<'a> {
    #[serde(rename = "textureGuid")]
    guid: &'a str,
    texture: &'a str,
    dimensions: [usize; 2],
    format_id: u8,
    format: &'a str,
    alpha: &'a str,
    rgb: &'a str,
    count: usize,
    settings: Settings,
    #[serde(rename = "storedST")]
    st: [f32; 4],
    stream_offset: u64,
    bytes: usize,
    sha256: &'a str,
    #[serde(default)]
    levels: Option<List<Level<'a>, 9>>,
    #[serde(default)]
    flags: Option<u32>,
    #[serde(default)]
    level0: Option<&'a str>,
    #[serde(default)]
    tail_offset: Option<usize>,
    #[serde(default)]
    tail_bytes: Option<usize>,
    #[serde(default)]
    chain: Option<&'a str>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Index<'a> {
    schema: u32,
    driver: &'a str,
    file: &'a str,
    format: &'a str,
    held: &'a str,
    levels: &'a str,
    coverage: &'a str,
    bytes: usize,
    sha256: &'a str,
    main_reference: Image<'a>,
    bindings: List<Binding<'a>, MAX_BINDINGS>,
    maps: List<Image<'a>, MAX_MAPS>,
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn pid(s: &str) -> bool {
    s.parse::<i64>().is_ok_and(|n| n != 0) && !s.starts_with(['+', '0']) && !s.starts_with("-0")
}
fn path_ok(s: &str) -> bool {
    s.len() <= 512
        && s.split('/').all(|c| {
            !c.is_empty()
                && c != "."
                && c != ".."
                && c.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.- ".contains(&b))
                && !c.ends_with([' ', '.'])
        })
}
fn metadata(path: &Path, dir: bool) -> Result<fs::Metadata> {
    let m = fs::symlink_metadata(path)?;
    check(if dir { m.is_dir() } else { m.is_file() }, Error::Path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        check(m.file_attributes() & 0x400 == 0, Error::Path)?;
    }
    Ok(m)
}
fn read(path: &Path, expected: Option<usize>, limit: usize, hash: &str) -> Result<Vec<u8>> {
    let n = usize::try_from(metadata(path, false)?.len()).map_err(|_| Error::Limit)?;
    check(
        (1..=limit).contains(&n) && expected.is_none_or(|x| x == n),
        Error::Limit,
    )?;
    let mut file = fs::File::open(path)?;
    let mut v = reserve(n)?;
    v.resize(n, 0);
    file.read_exact(&mut v)?;
    check(
        file.read(&mut [0])? == 0 && sha256(&v) == hash,
        Error::Digest,
    )?;
    Ok(v)
}
impl FileRef<'_> {
    fn validate(&self, cap: usize) -> Result<()> {
        check(
            (1..=cap).contains(&self.bytes) && hex(self.sha256, 64),
            Error::Limit,
        )
    }
    fn read(&self, root: &Path, name: &str, cap: usize) -> Result<Vec<u8>> {
        self.validate(cap)?;
        read(&root.join(name), Some(self.bytes), cap, self.sha256)
    }
}

fn digest(bytes: &[u8], pin: &str) -> Result<()> {
    check(sha256(bytes) == pin, Error::Digest)
}
fn smaller([x, y]: [usize; 2]) -> [usize; 2] {
    [(x / 2).max(1), (y / 2).max(1)]
}
impl Image<'_> {
    fn layout(&self) -> Result<()> {
        let [w, h] = self.dimensions;
        let s = &self.settings;
        check(
            [w, h].iter().all(|n| n.is_power_of_two() && *n <= 256)
                && self.count == 1 + w.max(h).ilog2() as usize
                && self.count >= 2,
            Error::Layout,
        )?;
        check(
            matches!(
                (self.format_id, self.format, self.alpha),
                (3, "RGB8", "absent") | (4, "RGBA8", "linear")
            ) && self.rgb == "sRGB"
                && s.aniso == 1
                && s.bias == 0.0
                && [s.u, s.v, s.w] == [1; 3]
                && self.st == [1., 1., 0., 0.]
                && hex(self.guid, 32)
                && pid(self.texture)
                && self.stream_offset.checked_add(self.bytes as u64).is_some(),
            Error::Profile,
        )
    }
    fn main(&self, g: Generation<'_>) -> Result<()> {
        self.layout()?;
        let level0 = self.level0.ok_or(Error::Profile)?;
        check(
            self.settings.filter == 0
                && self.flags == Some(POINT)
                && self.format_id == 4
                && self.levels.is_none()
                && self.chain == Some(self.sha256)
                && hex(self.sha256, 64)
                && hex(level0, 64),
            Error::Profile,
        )?;
        // GPU-054 owns full validation of the pack. Verify the cross-reference
        // to the actual packed row here, including its absolute tail address.
        let bytes = g.levels;
        check(
            bytes.get(..8) == Some(b"HMIP054A") && bytes.len() >= 16,
            Error::Generation,
        )?;
        let word = |s: &[u8]| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
        let n = word(&bytes[8..]);
        check(
            (1..=1024).contains(&n) && word(&bytes[12..]) == 0 && 16 + n * 48 <= bytes.len(),
            Error::Generation,
        )?;
        let base = 16 + n * 48;
        let mut size = self.dimensions;
        let first = 4 * size[0] * size[1];
        let mut total = first;
        for _ in 1..self.count {
            size = smaller(size);
            total += 4 * size[0] * size[1]
        }
        check(
            self.bytes == total && self.tail_bytes == Some(total - first),
            Error::Layout,
        )?;
        let mut id = [0; 32];
        for (i, b) in id.iter_mut().enumerate() {
            *b = u8::from_str_radix(&level0[i * 2..i * 2 + 2], 16).map_err(|_| Error::Digest)?
        }
        let mut rows = bytes[16..base]
            .as_chunks::<48>()
            .0
            .iter()
            .filter(|r| r[..32] == id);
        let row = rows.next().ok_or(Error::Generation)?;
        let pos = base.checked_add(word(&row[40..])).ok_or(Error::Layout)?;
        check(
            rows.next().is_none()
                && [word(&row[32..]) & 65535, word(&row[32..]) >> 16] == self.dimensions
                && row[36..40] == [POINT as u8, self.count as u8, 0, 0]
                && self.tail_offset == Some(pos)
                && self.tail_bytes == Some(word(&row[44..]))
                && pos <= bytes.len()
                && total - first <= bytes.len() - pos,
            Error::Generation,
        )
    }
    fn levels(&self) -> Result<&[Level<'_>]> {
        self.levels.as_deref().ok_or(Error::Layout)
    }
    fn extra(&self, main: &Image<'_>, bytes: &[u8], cursor: &mut usize) -> Result<()> {
        self.layout()?;
        check(
            self.level0.is_none()
                && self.tail_bytes.is_none()
                && self.tail_offset.is_none()
                && self.chain.is_none()
                && self.flags.is_none()
                && self.texture != main.texture
                && self.guid != main.guid
                && self.dimensions == main.dimensions,
            Error::Profile,
        )?;
        let start = *cursor;
        let mut size = self.dimensions;
        let levels = self.levels()?;
        check(levels.len() == self.count, Error::Layout)?;
        for (j, l) in levels.iter().enumerate() {
            let n = size[0] * size[1] * usize::from(self.format_id);
            check(
                l.level == j
                    && [l.width, l.height] == size
                    && l.bytes == n
                    && l.offset == *cursor
                    && self.stream_offset.checked_add((*cursor - start) as u64) == Some(l.stream)
                    && n <= bytes.len() - *cursor,
                Error::Layout,
            )?;
            digest(&bytes[*cursor..*cursor + n], l.sha256)?;
            *cursor += n;
            size = smaller(size);
        }
        check(*cursor - start == self.bytes, Error::Layout)?;
        digest(&bytes[start..*cursor], self.sha256)
    }
}

impl Binding<'_> {
    fn validate(&self, index: &Index<'_>, coverage: &Coverage<'_>) -> Result<()> {
        let map = index.maps.get(self.map).ok_or(Error::Layout)?;
        let item = coverage.items.get(&self.item.to_string())?;
        check(
            self.asset == item.asset
                && [self.model, self.mesh, self.material]
                    .iter()
                    .all(|s| hex(s, 32))
                && [self.renderer, self.root, self.mesh_id, self.material_id]
                    .iter()
                    .all(|s| pid(s))
                && hex(self.source, 64)
                && hex(self.cab_material, 64)
                && self.lod == 0
                && (0.0..=1.0).contains(&self.threshold)
                && path_ok(self.path)
                && path_ok(self.prefab)
                && self.prefab.ends_with(".prefab")
                && self.uv_source == "_MainTex_ST"
                && self.cutoff == 0.5
                && self.glossiness == 0.
                && self.gloss_scale == 1.
                && !self.condition.is_empty()
                && self.condition.len() <= 256,
            Error::Profile,
        )?;
        // These are program identities from GPU-059, never item selectors.
        match self.role {
            Role::Held => {
                check(
                    self.shader_id == "-4850512016903265157"
                        && self.shader_sha
                            == "641e48371d42338ae653ef61ecca6f86dde1c9820b22536873e4d1a720144178"
                        && self.property == "_MetallicGlossMap"
                        && self.keywords == ["_ALPHATEST_ON", "_METALLICGLOSSMAP"]
                        && self.read_in[..] == ["FORWARD", "FORWARD_DELTA", "DEFERRED"]
                        && map.format_id == 4
                        && map.settings.filter == 1,
                    Error::Profile,
                )?;
                let m = coverage.materials.get(self.material)?;
                check(
                    item.model == self.model
                        && item.root == self.root
                        && item.source == self.prefab
                        && item.actions == self.actions
                        && m.id == self.material_id
                        && m.source_sha256 == self.source
                        && m.shader_id == self.shader_id
                        && m.keys[..] == self.keywords
                        && m.emission == self.emission_stored
                        && m.specular == self.specular_stored
                        && m.main == index.main_reference.texture
                        && *m.extra.get(self.property)? == map.texture
                        && item.links.iter().any(|l| self.matches(l)),
                    Error::Binding,
                )
            }
            Role::Placed => {
                check(
                    self.shader_id == "2648795551334219967"
                        && self.shader_sha
                            == "9a4ab7bb4d73cf790077bdf6f4ec500bd0b27ff231e48503f32ea0ec8b865487"
                        && self.property == "_EmissionMap"
                        && self.keywords == ["_ALPHATEST_ON", "_EMISSION"]
                        && self.read_in[..] == ["FORWARD", "DEFERRED"]
                        && self.actions.is_empty()
                        && self.specular_stored.rgb() == [0.; 3]
                        && self.specular_stored.a == 1.
                        && self
                            .emission_stored
                            .rgb()
                            .iter()
                            .all(|v| v.is_finite() && *v >= 0.)
                        && self.emission_stored.a == 1.
                        && map.format_id == 3
                        && map.settings.filter == 0,
                    Error::Profile,
                )?;
                check(
                    self.model != item.model
                        && self.root != item.root
                        && self.prefab != item.source
                        && index.bindings.iter().any(|x| {
                            x.role == Role::Held
                                && x.item == self.item
                                && x.mesh == self.mesh
                                && x.mesh_id == self.mesh_id
                                && x.material != self.material
                                && x.material_id != self.material_id
                                && x.renderer != self.renderer
                        }),
                    Error::Binding,
                )
            }
        }
    }
    fn matches(&self, l: &Link<'_>) -> bool {
        self.role == Role::Held
            && self.material == l.material
            && self.mesh == l.mesh
            && self.path == l.path
            && self.lod == l.lod
            && self.renderer == l.renderer
    }
    fn placed<'a>(&'a self, main: &'a str) -> Placed<'a> {
        Placed {
            asset: self.asset,
            model: self.model,
            path: self.path,
            mesh: self.mesh,
            material: self.material,
            source_sha256: self.source,
            main_level0_sha256: main,
        }
    }
}
impl Index<'_> {
    fn validate(
        &self,
        receipt: &Receipt<'_>,
        g: Generation<'_>,
        data: &[u8],
        cov: &Coverage<'_>,
    ) -> Result<()> {
        check(
            self.schema == 1
                && self.driver == "material-059"
                && self.file == "maps.bin"
                && self.format
                    == "raw consecutive mip levels, y=0 at v=0, no padding, byte offsets from maps.bin start",
            Error::Profile,
        )?;
        check(
            self.held == g.held_sha256
                && hex(self.held, 64)
                && self.levels == g.levels_sha256
                && g.levels.len() <= MAX_PACK_BYTES
                && sha256(g.levels) == self.levels,
            Error::Generation,
        )?;
        check(
            self.coverage == receipt.coverage.sha256
                && self.bytes == data.len()
                && self.sha256 == receipt.maps.sha256,
            Error::Digest,
        )?;
        self.main_reference.main(g)?;
        let mut cursor = 0;
        for (i, m) in self.maps.iter().enumerate() {
            check(
                self.bindings.iter().any(|b| b.map == i)
                    && self.maps[..i]
                        .iter()
                        .all(|a| a.guid != m.guid && a.texture != m.texture),
                Error::Binding,
            )?;
            m.extra(&self.main_reference, data, &mut cursor)?;
        }
        check(cursor == data.len(), Error::Layout)?;
        for (i, b) in self.bindings.iter().enumerate() {
            b.validate(self, cov)?;
            check(
                !self.bindings[..i]
                    .iter()
                    .any(|a| a.role == b.role && a.item == b.item && a.path == b.path),
                Error::Binding,
            )?;
        }
        for (key, m) in &cov.materials.0.0 {
            check(
                hex(key, 32)
                    && pid(m.id)
                    && pid(m.shader_id)
                    && hex(m.source_sha256, 64)
                    && (m.main == "0" || pid(m.main)),
                Error::Binding,
            )?;
            if m.extra.0.is_empty() {
                check(
                    m.keys.is_empty() || m.keys[..] == ["_ALPHATEST_ON"],
                    Error::Profile,
                )?;
            } else {
                check(
                    self.bindings
                        .iter()
                        .any(|b| b.role == Role::Held && b.material == *key),
                    Error::Binding,
                )?;
            }
        }
        for (key, item) in &cov.items.0.0 {
            let id = key.parse::<u16>().map_err(|_| Error::Binding)?;
            check(
                id != 0
                    && id.to_string() == *key
                    && hex(item.asset, 32)
                    && hex(item.model, 32)
                    && pid(item.root)
                    && path_ok(item.source)
                    && item.source.ends_with(".prefab"),
                Error::Binding,
            )?;
            for (i, a) in item.actions.iter().enumerate() {
                check(
                    pid(a.clip)
                        && a.duration_ticks > 0
                        && a.slot as usize == i
                        && !item.actions[..i].iter().any(|x| x.name == a.name),
                    Error::Binding,
                )?;
            }
            for (i, l) in item.links.iter().enumerate() {
                let m = cov.materials.get(l.material)?;
                check(
                    l.node < 64
                        && path_ok(l.path)
                        && pid(l.renderer)
                        && hex(l.mesh, 32)
                        && !item.links[..i].iter().any(|x| {
                            x.node == l.node || x.path == l.path || x.renderer == l.renderer
                        }),
                    Error::Binding,
                )?;
                if !m.extra.0.is_empty() {
                    check(
                        self.bindings.iter().any(|b| b.item == id && b.matches(l)),
                        Error::Binding,
                    )?;
                }
            }
        }
        Ok(())
    }
}

// Resolve strings only at installation. The public bank exposes node indices
// and actual materials but not their GUIDs. Authenticated coverage supplies the
// join from item and node to material source, shader and renderer.
fn verify_main(main: &Image<'_>, up: &HeldUpload, slot: usize, g: Generation<'_>) -> Result<()> {
    let m = up.materials().get(slot).ok_or(Error::Binding)?;
    let [base, count, ..] = up.addresses().get(slot).ok_or(Error::Binding)?.0;
    check(
        m.family == 46
            && m.mode == 1
            && m.cutoff == 0.5
            && m.color == [1.; 4]
            && m.flags == POINT
            && count as usize + 1 == main.count,
        Error::Binding,
    )?;
    let mut size = main.dimensions;
    let mut chain = reserve(main.bytes)?;
    let side = usize::from(up.side());
    let tail = main.tail_offset.ok_or(Error::Layout)?;
    for level in 0..main.count {
        let r = if level == 0 {
            m.rect
        } else {
            up.addresses()
                .get(base as usize + level - 1)
                .ok_or(Error::Binding)?
                .0
        };
        let [x, y, w, h] = r.map(|n| n as usize);
        check(
            [w, h] == size && x + w <= side && y + h <= side,
            Error::Binding,
        )?;
        for j in y..y + h {
            let start = 4 * (j * side + x);
            chain.extend_from_slice(&up.rgba()[start..start + 4 * w]);
        }
        size = smaller(size);
    }
    let top = main.dimensions[0] * main.dimensions[1] * 4;
    check(
        sha256(&chain[..top]) == main.level0.ok_or(Error::Profile)?
            && chain[top..] == g.levels[tail..tail + chain.len() - top],
        Error::Generation,
    )?;
    digest(&chain, main.sha256)
}

struct Selection {
    held: [Option<usize>; 1024],
    placed: [Option<usize>; MAX_BINDINGS],
}
impl Selection {
    fn resolve(
        index: &Index<'_>,
        cov: &Coverage<'_>,
        g: Generation<'_>,
        bank: &HeldBank,
        up: &HeldUpload,
        placed: &[Placed<'_>],
    ) -> Result<Self> {
        let mut plan = Self {
            held: [None; 1024],
            placed: [None; MAX_BINDINGS],
        };
        let mut sources = [None; 1024];
        check(
            up.materials().len() <= plan.held.len() && placed.len() <= plan.placed.len(),
            Error::Limit,
        )?;
        for range in up.ranges() {
            let item = bank.item(range.id).ok_or(Error::Binding)?;
            let info = cov.items.get(&range.id.to_string())?;
            check(
                item.guid == info.asset
                    && item.actions().len() == info.actions.len()
                    && item
                        .actions()
                        .iter()
                        .zip(info.actions.iter())
                        .all(|(a, b)| {
                            a.action == b.name
                                && a.enabled == b.enabled
                                && a.duration_ticks == b.duration_ticks
                                && a.slot == b.slot
                                && b.clip.parse() == Ok(a.clip_path_id)
                        })
                    && item.parts().len() == range.part_count as usize
                    && info.links.iter().filter(|l| l.lod == 0).count() == item.parts().len(),
                Error::Binding,
            )?;
            let first = range.first_part as usize;
            for (p, packed) in item
                .parts()
                .iter()
                .zip(&up.parts()[first..first + range.part_count as usize])
            {
                let link = info
                    .links
                    .iter()
                    .find(|l| l.lod == 0 && l.node == p.node)
                    .ok_or(Error::Binding)?;
                let slot = packed.material as usize;
                check(
                    packed.node == p.node
                        && slot < up.materials().len()
                        && (p.node == 0
                            || item.node_name(usize::from(p.node)) == link.path.rsplit('/').next()),
                    Error::Binding,
                )?;
                let mat = cov.materials.get(link.material)?;
                if let Some(old) = sources[slot] {
                    check(old == link.material, Error::Binding)?;
                } else {
                    sources[slot] = Some(link.material)
                }
                if mat.extra.0.is_empty() {
                    continue;
                }
                let b = index
                    .bindings
                    .iter()
                    .find(|b| b.item == range.id && b.matches(link))
                    .ok_or(Error::Binding)?;
                let tex = p.material.texture.as_ref().ok_or(Error::Binding)?;
                let main = &index.main_reference;
                check(
                    p.material.scale == [1.; 2]
                        && p.material.offset == [0.; 2]
                        && p.material.mode == 1
                        && p.material.cutoff == b.cutoff
                        && p.material.color == [1.; 4]
                        && p.material.shader
                            == "{fileID: 46, guid: 0000000000000000f000000000000000, type: 0}"
                        && [tex.width, tex.height] == main.dimensions
                        && tex.srgb
                        && tex.mipmaps
                        && tex.filter_mode == 0
                        && tex.wrap_u == 1
                        && tex.wrap_v == 1
                        && Some(sha256(&tex.rgba).as_str()) == main.level0,
                    Error::Binding,
                )?;
                if let Some(old) = plan.held[slot] {
                    check(old == b.map, Error::Binding)?;
                } else {
                    verify_main(main, up, slot, g)?;
                    plan.held[slot] = Some(b.map);
                }
            }
        }
        let base = index.main_reference.level0.ok_or(Error::Profile)?;
        for (i, p) in placed.iter().enumerate() {
            let mut candidates = index
                .bindings
                .iter()
                .filter(|b| b.role == Role::Placed && b.placed(base) == *p);
            let bind = candidates.next().ok_or(Error::Binding)?;
            check(candidates.next().is_none(), Error::Binding)?;
            plan.placed[i] = Some(bind.map)
        }
        Ok(plan)
    }
}

/// [first rectangle, number of smaller levels, GPU-053 flags, kind].
/// Kind 1 = metallic/smoothness, 2 = emission. Zero means no sample.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, align(16))]
struct Address([u32; 4]);

#[derive(Default)]
pub struct HeldChannels {
    size: [u32; 2],
    rgba: Vec<u8>,
    rects: Vec<MipRecord>,
    held: Vec<Address>,
    placed: Vec<Address>,
}

impl HeldChannels {
    /// Pass the directory containing receipt.json and its independently pinned
    /// receipt SHA. None is the explicit legacy path. A damaged Some is fatal.
    /// The caller owns the trusted parent directory and keeps inputs immutable.
    pub fn load(
        receipt: Option<(&Path, &str)>,
        generation: Generation<'_>,
        bank: &HeldBank,
        upload: &HeldUpload,
        placed: &[Placed<'_>],
    ) -> Result<Self> {
        let Some((root, pin)) = receipt else {
            return Ok(Self::default());
        };
        check(
            placed.len() <= MAX_BINDINGS && upload.materials().len() <= 1024,
            Error::Limit,
        )?;
        metadata(root, true)?;
        let bytes = read(&root.join("receipt.json"), None, RECEIPT_BYTES, pin)?;
        let r: Receipt = serde_json::from_slice(&bytes).map_err(Error::Json)?;
        // controls.json is an offline oracle. Never load its samples at install.
        r.controls.validate(COVERAGE_BYTES)?;
        let doc = r.index.read(root, "index.json", INDEX_BYTES)?;
        let index: Index = serde_json::from_slice(&doc).map_err(Error::Json)?;
        let rows = r.coverage.read(root, "coverage.json", COVERAGE_BYTES)?;
        let coverage: Coverage = serde_json::from_slice(&rows).map_err(Error::Json)?;
        let maps = r.maps.read(root, "maps.bin", MAP_BYTES)?;
        index.validate(&r, generation, &maps, &coverage)?;
        let plan = Selection::resolve(&index, &coverage, generation, bank, upload, placed)?;
        drop(coverage);
        drop(rows);
        Self::pack(
            &index.maps,
            &maps,
            &plan,
            upload.materials().len(),
            placed.len(),
        )
    }

    fn pack(
        images: &[Image<'_>],
        data: &[u8],
        selection: &Selection,
        held: usize,
        placed: usize,
    ) -> Result<Self> {
        // Stack one strip per selected texture. Its smaller levels fit to the
        // right of level zero. Count first so a no-map selection costs no page.
        let mut addresses = [Address::default(); MAX_MAPS];
        let mut layout = [MipRecord::default(); MAX_MAPS * 9];
        let (mut width, mut height, mut n) = (0, 0, 0);
        for (i, m) in images.iter().enumerate() {
            let held_map = selection.held.contains(&Some(i));
            let placed_map = selection.placed.contains(&Some(i));
            if !held_map && !placed_map {
                continue;
            }
            check(held_map != placed_map, Error::Profile)?;
            let [w, h] = m.dimensions;
            let flags = if m.settings.filter == 1 {
                BILINEAR
            } else {
                POINT
            };
            let kind = if held_map { METAL } else { EMISSION };
            addresses[i] = Address([n as u32, (m.count - 1) as u32, flags, kind]);
            let mut y = height;
            for l in m.levels()? {
                let x = if l.level == 0 { 0 } else { w };
                layout[n] = MipRecord([x as u32, y as u32, l.width as u32, l.height as u32]);
                n += 1;
                width = width.max(x + l.width);
                if l.level > 0 {
                    y += l.height
                }
            }
            height = y.max(height + h);
            check(width <= PAGE && height <= PAGE, Error::Limit)?;
        }
        if n == 0 {
            return Ok(Self::default());
        }
        let mut page = Self {
            size: [width as u32, height as u32],
            rgba: reserve(4 * width * height)?,
            rects: reserve(n)?,
            held: reserve(held)?,
            placed: reserve(placed)?,
        };
        check(page.retained_bytes() <= MAX_RETAINED, Error::Limit)?;
        page.rgba.resize(4 * width * height, 0);
        page.rects.extend_from_slice(&layout[..n]);
        let resolve = |&v: &Option<usize>| v.map(|i| addresses[i]).unwrap_or_default();
        page.held.extend(selection.held[..held].iter().map(resolve));
        page.placed
            .extend(selection.placed[..placed].iter().map(resolve));
        for (i, m) in images.iter().enumerate() {
            let [first, _, _, kind] = addresses[i].0;
            if kind == 0 {
                continue;
            }
            let stride = usize::from(m.format_id);
            for l in m.levels()? {
                let [x, y, w, h] = layout[first as usize + l.level].0.map(|x| x as usize);
                for j in 0..h {
                    let a = l.offset + j * w * stride;
                    let dest = 4 * ((y + j) * width + x);
                    let row = &mut page.rgba[dest..dest + 4 * w];
                    let raw = &data[a..a + w * stride];
                    if stride == 4 {
                        row.copy_from_slice(raw)
                    } else {
                        for (dst, src) in row
                            .as_chunks_mut::<4>()
                            .0
                            .iter_mut()
                            .zip(raw.as_chunks::<3>().0)
                        {
                            dst[..3].copy_from_slice(src);
                            dst[3] = 255;
                        }
                    }
                }
            }
        }
        Ok(page)
    }
    pub fn size(&self) -> [u32; 2] {
        self.size
    }
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
    pub fn rects(&self) -> &[MipRecord] {
        &self.rects
    }
    pub fn retained_bytes(&self) -> usize {
        size_of::<Self>()
            + self.rgba.capacity()
            + self.rects.capacity() * size_of::<MipRecord>()
            + (self.held.capacity() + self.placed.capacity()) * size_of::<Address>()
    }
    fn channel(&self, addr: &Address) -> Option<Channel<'_>> {
        (addr.0[3] != 0).then_some(Channel {
            page: self,
            addr: *addr,
        })
    }
    /// GPU-055 flat material index, not item ID or mesh slot.
    pub fn held(&self, material: u32) -> Option<Channel<'_>> {
        self.channel(self.held.get(material as usize)?)
    }
    pub fn placed(&self, slot: usize) -> Option<Channel<'_>> {
        self.channel(self.placed.get(slot)?)
    }
}

/// A borrowed address cannot be sampled against a replacement page.
#[derive(Clone, Copy)]
pub struct Channel<'a> {
    page: &'a HeldChannels,
    addr: Address,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sample {
    MetallicGloss { metallic: f32, smoothness: f32 },
    Emission([f32; 3]),
}
impl Channel<'_> {
    pub fn words(self) -> [u32; 4] {
        self.addr.0
    }

    /// Coordinates and derivatives are in base-level pixels, already transformed
    /// by the main UV scale/offset. No derivative of a clamped UV is used.
    pub fn sample(
        self,
        uv_px: [f32; 2],
        dx: [f32; 2],
        dy: [f32; 2],
        emission_linear: [f32; 3],
    ) -> Result<Sample> {
        let squared = |[x, y]: [f32; 2]| x * x + y * y;
        let (a, b) = (squared(dx), squared(dy));
        check(a.is_finite() && b.is_finite(), Error::Sample)?;
        self.sample_squared(uv_px, a.max(b), emission_linear)
    }
    fn sample_squared(self, uv_px: [f32; 2], rho: f32, emission: [f32; 3]) -> Result<Sample> {
        let [first, last, _, kind] = self.addr.0;
        check(
            uv_px.iter().all(|n| n.is_finite()) && rho.is_finite() && rho >= 0.,
            Error::Sample,
        )?;
        let mut threshold = 2.;
        let mut level = 0;
        while level < last && rho >= threshold {
            level += 1;
            threshold *= 4.;
        }
        let rects = &self.page.rects;
        let [_, _, w, h] = rects[first as usize].0;
        let [x, y, width, height] = rects[(first + level) as usize].0;
        let local =
            |v: f32, side: u32, base: u32| v.clamp(0., base as f32) * (side as f32 / base as f32);
        let u = local(uv_px[0], width, w);
        let v = local(uv_px[1], height, h);
        let fetch = |i: i32, j: i32| {
            let x = x + i.clamp(0, width as i32 - 1) as u32;
            let y = y + j.clamp(0, height as i32 - 1) as u32;
            let p = 4 * ((y * self.page.size[0] + x) as usize);
            &self.page.rgba[p..p + 4]
        };
        fn linear(x: u8) -> f32 {
            let s = f32::from(x) / 255.;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        if kind == EMISSION {
            check(
                emission.iter().all(|x| x.is_finite() && *x >= 0.),
                Error::Sample,
            )?;
            let rgb = fetch(u.floor() as i32, v.floor() as i32);
            return Ok(Sample::Emission(std::array::from_fn(|i| {
                linear(rgb[i]) * emission[i]
            })));
        }
        let (s, t) = (u - 0.5, v - 0.5);
        let (i, j) = (s.floor() as i32, t.floor() as i32);
        let (fx, fy) = (s - i as f32, t - j as f32);
        let mix = |a: f32, b: f32, x: f32| a + (b - a) * x;
        let filter = |decode: fn(&[u8]) -> f32| {
            let row = |y| mix(decode(fetch(i, y)), decode(fetch(i + 1, y)), fx);
            mix(row(j), row(j + 1), fy)
        };
        Ok(Sample::MetallicGloss {
            metallic: filter(|p| linear(p[0])),
            smoothness: filter(|p| f32::from(p[3]) / 255.),
        })
    }
}
