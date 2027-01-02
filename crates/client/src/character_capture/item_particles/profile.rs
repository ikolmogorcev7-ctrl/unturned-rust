//! CONTENT-063 v1. Only the two named files are opened. Metadata paths are
//! identifiers, never file names to follow. All model strings resolve at spawn.
use super::{Error, Forces, Instance, LIMIT, Lod, Node, Result, Rules, Source, View, check};
use native_assets::source::sha256;
use serde::{
    Deserialize, Deserializer,
    de::{self, IgnoredAny, SeqAccess, Visitor},
};
use std::{fmt, fs, io::Read, mem::size_of, path::Path};

const MODELS: usize = 64;
const DOCUMENT: usize = 128 * 1024;
const PIXELS: usize = 64 * 64 * 4;
const MAX_BANK: usize = 128 * 1024;

#[derive(Clone, Copy)]
pub struct Bundle<'a> {
    /// Caller-owned immutable directory and separately trusted manifest pins.
    pub root: &'a Path,
    pub json_sha256: &'a str,
    pub rgba_sha256: &'a str,
}

fn reserve<T>(n: usize) -> Result<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Error::Limit)?;
    check(v.capacity() <= n, Error::Limit)?;
    Ok(v)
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
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn read(root: &Path, name: &str, pin: &str, max: usize, exact: bool) -> Result<Vec<u8>> {
    check(hex(pin, 64), Error::Digest)?;
    let path = root.join(name);
    let len = usize::try_from(metadata(&path, false)?.len()).map_err(|_| Error::Limit)?;
    check(
        (1..=max).contains(&len) && (!exact || len == max),
        Error::Limit,
    )?;
    let mut f = fs::File::open(&path)?;
    let mut bytes = reserve(len)?;
    bytes.resize(len, 0);
    f.read_exact(&mut bytes)?;
    check(
        f.read(&mut [0])? == 0 && sha256(&bytes) == pin,
        Error::Digest,
    )?;
    Ok(bytes)
}
fn guid(s: &str) -> Result<u128> {
    check(hex(s, 32), Error::Binding)?;
    let n = u128::from_str_radix(s, 16).map_err(|_| Error::Binding)?;
    check(n != 0, Error::Binding)?;
    Ok(n)
}
fn pid(s: &str) -> Result<i64> {
    let v = s.parse::<i64>().map_err(|_| Error::Binding)?;
    check(
        v != 0 && !s.starts_with(['+', '0']) && !s.starts_with("-0"),
        Error::Binding,
    )?;
    Ok(v)
}
fn label(s: &str) -> bool {
    s.len() <= 256
        && s.split('/').all(|c| {
            !c.is_empty()
                && c != "."
                && c != ".."
                && !c.ends_with(['.', ' '])
                && c.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.- ".contains(&b))
        })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Simulation<'a> {
    space: &'a str,
    scaling: &'a str,
    culling: &'a str,
    length: f64,
    speed: f64,
    #[serde(rename = "loop")]
    looping: bool,
    play_on_awake: bool,
    delay: f64,
    auto_seed: bool,
    limit: usize,
    duration: [f64; 2],
    per_second: [f64; 2],
    initial_speed: f64,
    initial_size: f64,
    gravity: f64,
    angle: [f64; 2],
    angular_speed: [f64; 2],
    shape: &'a str,
    radius: f64,
    thickness: f64,
    arc_deg: f64,
    random_arc: bool,
    force_world_y: [f64; 2],
    force_randomize_per_frame: bool,
    external_multiplier: f64,
    external_mask: u32,
    size_time_value_in_out: [[f64; 4]; 3],
    rgb: [f32; 3],
    alpha_time_u16_value: [(u16, f64); 5],
}
fn range([a, b]: [f64; 2], min: f64, max: f64) -> bool {
    a >= min && a <= b && b <= max
}
impl Simulation<'_> {
    fn rules(&self, flip: f64) -> Result<Rules> {
        let curve = self.size_time_value_in_out;
        let alpha = self.alpha_time_u16_value;
        check(
            self.space == "local"
                && self.scaling == "hierarchy"
                && self.culling == "automatic"
                && self.looping
                && self.play_on_awake
                && self.delay == 0.
                && self.auto_seed
                && self.initial_speed == 0.
                && self.gravity == 0.
                && self.shape == "circle"
                && self.thickness == 1.
                && self.arc_deg == 360.
                && self.random_arc
                && !self.force_randomize_per_frame
                && self.external_mask == u32::MAX,
            Error::Profile,
        )?;
        check(
            (1..=LIMIT).contains(&self.limit)
                && (0.01..=10.).contains(&self.length)
                && (0.01..=10.).contains(&self.speed)
                && range(self.duration, 0.01, 10.)
                && range(self.per_second, 0.01, 10.)
                && range(self.force_world_y, -100., 100.)
                && range(self.angle, -100., 100.)
                && range(self.angular_speed, -100., 100.)
                && (0. ..=10.).contains(&self.external_multiplier)
                && (0. ..=10.).contains(&self.radius)
                && (0. ..=10.).contains(&self.initial_size)
                && (0. ..=1.).contains(&flip)
                && self.rgb.iter().all(|x| (0. ..=1.).contains(x)),
            Error::Limit,
        )?;
        check(
            curve[0][0] == 0.
                && curve[2][0] == 1.
                && curve[1][0] > 0.
                && curve[1][0] < 1.
                && curve.iter().all(|&[_, y, i, o]| {
                    (0. ..=10.).contains(&y) && i.abs() <= 100. && o.abs() <= 100.
                })
                && alpha[0].0 == 0
                && alpha[4].0 == u16::MAX
                && alpha.windows(2).all(|p| p[0].0 < p[1].0)
                && alpha.iter().all(|(_, v)| (0. ..=1.).contains(v)),
            Error::Profile,
        )?;
        Ok(Rules {
            length: self.length,
            speed: self.speed,
            limit: self.limit,
            lifetime: self.duration,
            rate: self.per_second,
            radius: self.radius,
            size: self.initial_size,
            acceleration: self.force_world_y,
            external: self.external_multiplier,
            angle: self.angle,
            spin: self.angular_speed,
            flip,
            rgb: self.rgb,
            curve,
            alpha,
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mip<'a> {
    width: usize,
    height: usize,
    sha256: &'a str,
    bytes: usize,
    offset: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Texture<'a> {
    path_id: &'a str,
    asset: &'a str,
    guid: &'a str,
    sha256: &'a str,
    format: u8,
    color_space: u8,
    filter: u8,
    aniso: u8,
    wrap: [u8; 2],
    mip_bias: f32,
    mips: [Mip<'a>; 1],
    file: &'a str,
    layout: &'a str,
    uv_scale: [f32; 2],
    uv_offset: [f32; 2],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Render<'a> {
    material_id: &'a str,
    material: &'a str,
    shader: &'a str,
    queue: u16,
    lighting: f32,
    z_write: f32,
    blend: [f32; 2],
    soft_particles: f32,
    distortion: f32,
    mode: &'a str,
    allow_roll: bool,
    flip_x: f64,
    min_size: f32,
    max_size: f32,
    texture: Texture<'a>,
}
impl Render<'_> {
    fn validate(&self, pin: &str) -> Result<()> {
        let t = &self.texture;
        let m = &t.mips[0];
        pid(self.material_id)?;
        pid(t.path_id)?;
        guid(self.material)?;
        guid(t.guid)?;
        check(
            self.shader == "Particles/Standard Surface"
                && self.queue == 3000
                && self.lighting == 1.
                && self.z_write == 0.
                && self.blend == [5., 10.]
                && self.soft_particles == 0.
                && self.distortion == 0.
                && self.mode == "view_billboard"
                && self.allow_roll
                && self.min_size == 0.
                && self.max_size == 0.5,
            Error::Profile,
        )?;
        check(
            t.file == "steam.rgba"
                && label(t.asset)
                && hex(t.sha256, 64)
                && t.layout == "RGBA8 top to bottom"
                && t.format == 4
                && t.color_space == 1
                && t.filter == 0
                && t.aniso == 16
                && t.wrap == [1; 2]
                && t.mip_bias == 0.
                && t.uv_scale == [1.; 2]
                && t.uv_offset == [0.; 2],
            Error::Profile,
        )?;
        check(
            (1..=64).contains(&m.width)
                && (1..=64).contains(&m.height)
                && m.width * m.height * 4 == m.bytes
                && m.offset == 0
                && m.bytes <= PIXELS,
            Error::Limit,
        )?;
        check(m.sha256 == pin, Error::Digest)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Route<'a> {
    model: &'a str,
    layer: u8,
    #[serde(default)]
    snapshot: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Visibility<'a> {
    #[serde(borrow)]
    ground: Route<'a>,
    inventory: Route<'a>,
    first: Route<'a>,
    third: Route<'a>,
    inspect: Route<'a>,
    require_lod: u8,
}
impl Visibility<'_> {
    fn layers(&self) -> Result<[u8; 5]> {
        let views = [
            &self.ground,
            &self.inventory,
            &self.first,
            &self.third,
            &self.inspect,
        ];
        check(
            self.require_lod == 0
                && views.iter().enumerate().all(|(i, r)| {
                    r.layer < 32
                        && r.model == if i < 2 { "item" } else { "equip" }
                        && r.snapshot == (i == 1)
                }),
            Error::Profile,
        )?;
        Ok(views.map(|v| v.layer))
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model<'a> {
    path: &'a str,
    guid: &'a str,
    root: &'a str,
    anchor: &'a str,
    node: &'a str,
    offset_native: [f32; 3],
    lod0: f32,
    prewarm: bool,
    #[serde(rename = "moveWithTransform")]
    space: u8,
    max_particles: usize,
    particle: &'a str,
    renderer: &'a str,
    lod1: f32,
    reference_native: [f32; 3],
    group_size: f32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair<'a> {
    #[serde(borrow)]
    item: Model<'a>,
    equip: Model<'a>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row<'a> {
    id: u16,
    guid: &'a str,
    models: Pair<'a>,
    parent: u8,
    node: u8,
    material: &'a str,
    texture: &'a str,
    // Catalog information is authenticated but never used to trigger effects.
    #[serde(rename = "dat")]
    _dat: IgnoredAny,
    #[serde(rename = "dat_sha256")]
    _hash: IgnoredAny,
    #[serde(rename = "warmth")]
    _warmth: IgnoredAny,
    #[serde(rename = "audio_use")]
    _audio_use: IgnoredAny,
    #[serde(rename = "audio")]
    _audio: IgnoredAny,
    #[serde(rename = "hook")]
    _hook: IgnoredAny,
    #[serde(rename = "instance")]
    _instance: IgnoredAny,
    #[serde(rename = "actions")]
    _actions: IgnoredAny,
    #[serde(rename = "reward")]
    _reward: IgnoredAny,
}

struct Rows<'a>(Vec<Row<'a>>);
impl<'de: 'a, 'a> Deserialize<'de> for Rows<'a> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Bounded;
        impl<'de> Visitor<'de> for Bounded {
            type Value = Rows<'de>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "up to {MODELS} particle sources")
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut v = Vec::new();
                while let Some(row) = seq.next_element()? {
                    if v.len() == MODELS {
                        return Err(de::Error::custom("particle source limit"));
                    }
                    v.try_reserve_exact(1).map_err(de::Error::custom)?;
                    v.push(row);
                }
                Ok(Rows(v))
            }
        }
        d.deserialize_seq(Bounded)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document<'a> {
    schema: u8,
    units: &'a str,
    models: Rows<'a>,
    simulation: Simulation<'a>,
    visibility: Visibility<'a>,
    render: Render<'a>,
}

struct Binding {
    model: u128,
    anchor: String,
    node: Node,
    prewarm: bool,
    lod: Lod,
}
impl Binding {
    fn verify(&self, asset: u128, source: Source<'_>) -> Result<()> {
        check(
            guid(source.asset_guid)? == asset
                && guid(source.model_guid)? == self.model
                && self.anchor == source.anchor
                && self.node == source.node,
            Error::Binding,
        )
    }
}
impl Model<'_> {
    fn bind(&self, node: Node, rules: &Rules) -> Result<Binding> {
        let ids = [
            pid(self.node)?,
            pid(self.root)?,
            pid(self.particle)?,
            pid(self.renderer)?,
        ];
        let (root, _) = self.anchor.split_once('/').ok_or(Error::Path)?;
        check(
            label(self.anchor)
                && label(self.path)
                && self.path.ends_with(&format!("/{root}.prefab"))
                && ids.iter().enumerate().all(|(i, id)| !ids[..i].contains(id)),
            Error::Path,
        )?;
        check(
            self.offset_native
                .iter()
                .chain(&self.reference_native)
                .all(|v| v.abs() <= 1024.)
                && self.space == 0
                && self.max_particles == rules.limit
                && self.lod1 > 0.
                && self.lod1 < self.lod0
                && self.lod0 <= 1.
                && self.group_size > 0.
                && self.group_size <= 1024.,
            Error::Profile,
        )?;
        let mut anchor = String::new();
        anchor
            .try_reserve_exact(self.anchor.len())
            .map_err(|_| Error::Limit)?;
        anchor.push_str(self.anchor);
        Ok(Binding {
            model: guid(self.guid)?,
            anchor,
            node,
            prewarm: self.prewarm,
            lod: Lod {
                lod0: self.lod0,
                lod1: self.lod1,
                group_size: self.group_size,
                reference_native: self.reference_native.into(),
            },
        })
    }
}
/// Resolved exactly once per ground definition. No string matching at drop time.
#[derive(Clone, Copy, Debug)]
pub struct GroundRecipe {
    rules: Rules,
    lod: Lod,
    layer: u8,
    prewarm: bool,
}
impl GroundRecipe {
    pub fn spawn(self, seed: u64, forces: Forces) -> Result<Instance> {
        Instance::new(self.rules, self.lod, self.layer, self.prewarm, seed, forces)
    }
}

struct Entry {
    prefab: Box<str>,
    root: i64,
    offset: glam::Vec3,
    id: u16,
    asset: u128,
    item: Binding,
    equip: Binding,
}
pub struct ParticleBank {
    rules: Rules,
    layers: [u8; 5],
    entries: Vec<Entry>,
    size: [u32; 2],
    rgba: Vec<u8>,
}
impl ParticleBank {
    /// None disables the optional profile. A malformed Some is an error.
    /// Replace the installed bank and its instances together on success.
    pub fn load(bundle: Option<Bundle<'_>>) -> Result<Option<Self>> {
        let Some(b) = bundle else { return Ok(None) };
        metadata(b.root, true)?;
        let raw = read(b.root, "steam.json", b.json_sha256, DOCUMENT, false)?;
        let doc: Document = serde_json::from_slice(&raw).map_err(Error::Json)?;
        check(
            doc.schema == 1
                && doc.units
                    == "native metres seconds radians xyzw. angles below are source billboard angles"
                && !doc.models.0.is_empty(),
            Error::Profile,
        )?;
        doc.render.validate(b.rgba_sha256)?;
        let rules = doc.simulation.rules(doc.render.flip_x)?;
        let layers = doc.visibility.layers()?;
        let mut entries: Vec<Entry> = reserve(doc.models.0.len())?;
        for row in &doc.models.0 {
            let asset = guid(row.guid)?;
            check(
                row.id != 0
                    && entries.iter().all(|e| e.id != row.id && e.asset != asset)
                    && row.material == doc.render.material
                    && row.texture == doc.render.texture.guid
                    && row.models.item.guid != row.models.equip.guid
                    && row.parent < row.node
                    && row.node < 64,
                Error::Binding,
            )?;
            let item = row
                .models
                .item
                .bind(Node::Item(pid(row.models.item.node)?), &rules)?;
            let equip = row.models.equip.bind(
                Node::Equip {
                    parent: row.parent,
                    node: row.node,
                },
                &rules,
            )?;
            entries.push(Entry {
                prefab: row.models.item.path.into(),
                root: pid(row.models.item.root)?,
                offset: row.models.item.offset_native.into(),
                id: row.id,
                asset,
                item,
                equip,
            });
        }
        let m = &doc.render.texture.mips[0];
        let rgba = read(b.root, "steam.rgba", b.rgba_sha256, m.bytes, true)?;
        let bank = Self {
            rules,
            layers,
            entries,
            size: [m.width as u32, m.height as u32],
            rgba,
        };
        check(bank.retained_bytes() <= MAX_BANK, Error::Limit)?;
        Ok(Some(bank))
    }
    /// Pair every recipe with a live catalog entry at installation.
    pub fn definitions(&self) -> impl ExactSizeIterator<Item = u16> + '_ {
        self.entries.iter().map(|e| e.id)
    }
    pub fn size(&self) -> [u32; 2] {
        self.size
    }
    /// RGBA8, top row first, sRGB RGB and linear alpha, point and Clamp.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
    pub fn retained_bytes(&self) -> usize {
        size_of::<Self>()
            + self.entries.capacity() * size_of::<Entry>()
            + self.rgba.capacity()
            + self
                .entries
                .iter()
                .map(|e| e.prefab.len() + e.item.anchor.capacity() + e.equip.anchor.capacity())
                .sum::<usize>()
    }

    /// Match the independent page marker against the signed GameObject ID.
    /// The prefab root and emitter offset come only from the pinned bank.
    pub fn ground(&self, source: Source<'_>) -> Result<(&str, i64, glam::Vec3, GroundRecipe)> {
        check(source.view == View::Ground, Error::Binding)?;
        let row = self
            .entries
            .iter()
            .find(|e| e.id == source.id)
            .ok_or(Error::Binding)?;
        let item = &row.item;
        item.verify(row.asset, source)?;
        let recipe = GroundRecipe {
            rules: self.rules,
            lod: item.lod,
            layer: self.layers[0],
            prewarm: item.prewarm,
        };
        Ok((&row.prefab, row.root, row.offset, recipe))
    }

    /// Missing definitions are ordinary. Reject a known ID with another
    /// identity, view, model or anchor instead of attaching to a sibling.
    pub fn spawn(&self, source: Source<'_>, seed: u64, forces: Forces) -> Result<Option<Instance>> {
        let Some(row) = self.entries.iter().find(|e| e.id == source.id) else {
            let asset = guid(source.asset_guid)?;
            check(
                !self.entries.iter().any(|e| e.asset == asset),
                Error::Binding,
            )?;
            return Ok(None);
        };
        let (binding, i) = match source.view {
            View::Ground => (&row.item, 0),
            View::Inventory => (&row.item, 1),
            View::First => (&row.equip, 2),
            View::Third => (&row.equip, 3),
            View::Inspect => (&row.equip, 4),
        };
        binding.verify(row.asset, source)?;
        Instance::new(
            self.rules,
            binding.lod,
            self.layers[i],
            binding.prewarm,
            seed,
            forces,
        )
        .map(Some)
    }
}
