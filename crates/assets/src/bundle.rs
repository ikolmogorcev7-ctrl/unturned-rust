//! Bounded offline UnityFS import. No Unity/CLR is loaded or executed.
//! Large LZMA blocks are streamed to a caller-selected scratch directory so the
//! original core bundle does not require its 1.34 GiB decoded block in RAM.
pub(crate) mod audio_audit;
pub(crate) mod audit;
mod channels;
pub mod character;
mod geometry_budget;
pub mod item_icon;
mod mesh_preflight;
pub(crate) mod rig_matrix_layout;
pub mod surfaces;
pub mod witness;
pub use channels::{ImportedVertexChannels, VertexAttribute};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Write},
    path::Path,
    sync::Arc,
};
use unity_rs_core::{
    bundle::{BundleParseLimits, CompressionType, UnityFsBundle},
    loader::{AssetCollection, AssetLoadLimits, LoadedResource, LoadedSerializedFile},
    material::{MaterialReadLimits, read_material},
    mesh::{MeshReadLimits, MeshVertexAttribute, read_mesh_geometry_with_collection},
    renderer::{RendererReadLimits, read_mesh_renderer},
    scene::{
        SceneReadLimits, read_game_object, read_mesh_filter, read_transform,
        resolve_object_reference,
    },
    serialized::{
        ContainerMetadataReadLimits, ObjectReference, SerializedFile, SerializedOpenOptions,
        SerializedParseLimits,
    },
    source::Region,
    texture::{TextureReadLimits, read_texture2d},
    type_tree::{TypeTreeReadLimits, TypeValue},
};

type Key = (usize, i64);
type Matrix = [[f32; 4]; 4];
type ImportResult<T> = Result<T, String>;
const MAX_INPUT: u64 = 512 * 1024 * 1024;
const MAX_EXPANDED: u64 = 2 * 1024 * 1024 * 1024;
const MAX_BLOCK_RAM: u64 = 64 * 1024 * 1024;
const MAX_PREFAB_NODES: usize = 4096;
const MAX_PREFAB_VERTICES: usize = 200_000;
const MAX_TEXTURE_ID_BYTES: usize = 256;
// U3 SDK c8f74c4 ProjectSettings/TagManager.asset, confirmed against the installed
// 2022.3.62f3 TagManager and Ladder_Wood_0 GameObject/BoxCollider metadata.
const LADDER_TAG_ID: u16 = 20017;
const LADDER_LAYER: i32 = 25;

/// Exact parent paths used by SDK InteractableObjectRubble, not a global
/// convention for any GameObject that happens to be named Alive or Dead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RubbleScope {
    Root,
    Sections,
    Section,
    Other,
}

fn rubble_child_scope(parent: RubbleScope, name: &str) -> RubbleScope {
    match (parent, name) {
        (RubbleScope::Root, "Sections") => RubbleScope::Sections,
        (RubbleScope::Sections, name)
            if matches!(
                name.as_bytes(),
                [b'S', b'e', b'c', b't', b'i', b'o', b'n', b'_', b'0'..=b'7']
            ) =>
        {
            RubbleScope::Section
        }
        _ => RubbleScope::Other,
    }
}

fn intact_rubble_active(enabled: bool, parent: RubbleScope, name: &str, authored: bool) -> bool {
    if enabled && matches!(parent, RubbleScope::Root | RubbleScope::Section) {
        match name {
            "Alive" => return true,
            "Dead" => return false,
            _ => {}
        }
    }
    authored
}

#[derive(Clone, Debug)]
pub struct ImportedTexture {
    pub id: String,
    pub width: u32,
    pub height: u32,
    /// RGBA8, top row first. UVs retain Unity's bottom-left convention.
    /// Shared across materials and prefab instances rather than copied per primitive.
    pub rgba: Arc<Vec<u8>>,
}
#[derive(Clone, Debug)]
pub struct ImportedMaterial {
    pub name: String,
    pub shader: String,
    pub color: [f32; 4],
    pub uv_scale: [f32; 2],
    pub uv_offset: [f32; 2],
    pub texture: Option<ImportedTexture>,
}
#[derive(Clone, Debug)]
pub struct ImportedPrimitive {
    pub name: String,
    /// Unity coordinates after descendant transforms and the retained root scale.
    /// Root position/rotation are replaced by the map instance (SDK Instantiate).
    pub positions: Vec<[f32; 3]>,
    /// Original vertex normals, transformed with the inverse transpose of the
    /// same combined prefab transform as positions. None explicitly requires
    /// the preview's diagnosed face-normal fallback.
    pub normals: Option<Vec<[f32; 3]>>,
    /// Decoded authored mesh-local channels and separately transformed prefab
    /// tangents. Shared by material submeshes; no native Z or UV V reflection.
    pub authored: Arc<ImportedVertexChannels>,
    /// Legacy preview UV0; missing source becomes [0,0]. See authored.uv0.
    pub uv: Vec<[f32; 2]>,
    /// Legacy preview RGBA; missing source/components become one. See authored.colors.
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub material: ImportedMaterial,
}

#[derive(Clone, Debug)]
pub struct ImportedLadder {
    /// Collider Transform origin, used by SDK PlayerStance for the attach point;
    /// this deliberately differs from the BoxCollider's transformed center.
    pub anchor: [f32; 3],
    /// Original BoxCollider corners in prefab space, bit order X=1, Y=2, Z=4.
    pub corners: [[f32; 3]; 8],
    pub source_path_id: i64,
    pub tag_id: u16,
    pub layer: i32,
}
#[derive(Clone, Debug)]
pub struct ImportedPrefab {
    /// SDK ObjectAsset::validateModel: a unit-scale model lets the map replace
    /// its scale. Non-unit root scale stays authored and ignores placement scale.
    pub use_placement_scale: bool,
    pub primitives: Vec<ImportedPrimitive>,
    /// Prefab-space corner positions of exact original box colliders. Rotated
    /// boxes are kept as corners; the caller must not pretend their AABB is exact.
    pub boxes: Vec<[[f32; 3]; 8]>,
    /// Original non-convex mesh collider triangles in prefab coordinates.
    pub triangles: Vec<[[f32; 3]; 3]>,
    /// Source Collider.m_Material and ranges in these prefab-local arrays.
    pub collider_surfaces: Vec<surfaces::ColliderSurface>,
    /// CONTENT-006 companion, joined by source identity and original range.
    pub collider_queries: Vec<surfaces::query::ColliderQueryRecord>,
    /// Semantic ladder ray-query volumes, excluded from blocking colliders.
    pub ladders: Vec<ImportedLadder>,
    pub diagnostics: Vec<String>,
}

impl Default for ImportedPrefab {
    fn default() -> Self {
        Self {
            use_placement_scale: true,
            primitives: Vec::new(),
            boxes: Vec::new(),
            triangles: Vec::new(),
            collider_surfaces: Vec::new(),
            collider_queries: Vec::new(),
            ladders: Vec::new(),
            diagnostics: Vec::new(),
        }
    }
}

pub struct BundleReader {
    collection: AssetCollection,
    containers: HashMap<String, Vec<Key>>,
    textures: HashMap<Key, ImportedTexture>,
    decoded_texture_bytes: usize,
    // Keep the file alive until all source-bound collection regions are dropped.
    _scratch: tempfile::NamedTempFile,
    pub unity_version: String,
    pub object_count: usize,
    pub expanded_bytes: u64,
}

fn text_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Verify the numeric tag/layer contract used by this pinned original-content
/// importer. Stripped TagManager layout has only been checked on this exact
/// engine revision; a newer revision must be audited instead of guessed.
fn tag_manager_file(path: &Path) -> ImportResult<(SerializedFile, usize)> {
    let metadata = fs::symlink_metadata(path).map_err(text_error)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 8 * 1024 * 1024
    {
        return Err("TagManager must be a regular file no larger than 8 MiB".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err("TagManager reparse points are refused".into());
        }
    }
    let file = SerializedFile::open_with_limits(
        Region::from_file(path).map_err(text_error)?,
        SerializedParseLimits {
            maximum_metadata_bytes: 4 * 1024 * 1024,
            maximum_types: 256,
            maximum_objects: 256,
            maximum_total_type_tree_nodes: 100_000,
            ..Default::default()
        },
    )
    .map_err(text_error)?;
    if file.unity_version.full_version != "2022.3.62f3"
        || file.header.version.0 != 22
        || file.header.endianness != 0
        || file.target_platform == -2
    {
        return Err(format!(
            "Unsupported TagManager layout: Unity {}, serialized format {}, endian {}, target {}. Audited layout is the 2022.3.62f3 little-endian player build.",
            file.unity_version.full_version,
            file.header.version.0,
            file.header.endianness,
            file.target_platform
        ));
    }
    let mut tag_managers = file
        .objects
        .iter()
        .enumerate()
        .filter(|(_, o)| o.class_id == 78);
    let (index, _) = tag_managers.next().ok_or("TagManager class 78 is absent")?;
    if tag_managers.next().is_some() {
        return Err("Multiple TagManager objects are unsupported".into());
    }
    Ok((file, index))
}

/// Preserve the existing ladder prerequisite while sharing its bounded reader.
pub fn verify_ladder_contract(path: &Path) -> ImportResult<()> {
    let catalog = surfaces::tags::read_tag_catalog(path)?;
    verify_ladder_names(&catalog.custom_tags, &catalog.layers)
}
fn verify_ladder_names(tags: &[String], layers: &[String]) -> ImportResult<()> {
    if tags.get(17).map(String::as_str) != Some("Ladder")
        || layers.len() != 32
        || layers.get(25).map(String::as_str) != Some("Ladder")
    {
        return Err(
            "Installed TagManager does not match the pinned Ladder tag 20017 / layer 25 contract"
                .into(),
        );
    }
    Ok(())
}
#[cfg(test)]
fn verify_tag_manager_prefix(bytes: &[u8]) -> ImportResult<()> {
    let (tags, layers) = surfaces::tags::parse_prefix(bytes)?;
    verify_ladder_names(&tags, &layers)
}
impl BundleReader {
    /// Offline import only. The original file is opened read-only; all decoded
    /// storage goes to `scratch_dir`, never a global OS temporary directory.
    pub fn open(path: &Path, scratch_dir: &Path) -> ImportResult<Self> {
        let meta = fs::symlink_metadata(path).map_err(text_error)?;
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_INPUT {
            return Err("Bundle is not a regular file or exceeds 512 MiB input budget".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err("Bundle reparse points are refused".into());
            }
        }
        let input = Region::from_file(path).map_err(text_error)?;
        let bundle = UnityFsBundle::open_with_limits(
            &input,
            BundleParseLimits {
                max_blocks_info_size: 16 * 1024 * 1024,
                max_blocks: 65_536,
                max_entries: 65_536,
                max_path_length: 4096,
                max_entry_read_size: MAX_EXPANDED,
                max_uncompressed_block_size: MAX_EXPANDED,
                max_compressed_block_size: MAX_INPUT,
                max_lzma_memory_kib: 64 * 1024,
                ..Default::default()
            },
        )
        .map_err(text_error)?;
        if bundle.header.common.unity_revision.full_version.len() > 128 {
            return Err("Bundle Unity version exceeds128-byte import metadata budget".into());
        }
        let expanded_bytes = bundle
            .blocks
            .iter()
            .try_fold(0u64, |sum, b| {
                sum.checked_add(u64::from(b.uncompressed_size))
            })
            .ok_or("Expanded size overflow")?;
        if expanded_bytes > MAX_EXPANDED {
            return Err("Bundle exceeds 2 GiB decoded disk budget".into());
        }
        let mut scratch = tempfile::NamedTempFile::new_in(scratch_dir).map_err(text_error)?;
        for block in &bundle.blocks {
            let region = input
                .subregion(block.compressed_offset, u64::from(block.compressed_size))
                .map_err(text_error)?;
            match block.compression {
                CompressionType::None => {
                    if block.compressed_size != block.uncompressed_size { return Err("Stored block size mismatch".into()); }
                    let copied=std::io::copy(&mut region.cursor(), &mut scratch).map_err(text_error)?;
                    if copied != u64::from(block.uncompressed_size) { return Err("Stored block truncated".into()); }
                }
                CompressionType::Lzma => spool_lzma(region.cursor(), u64::from(block.uncompressed_size), &mut scratch)?,
                // The original core uses one large LZMA block. Supporting large
                // LZ4/Zstd/Oodle blocks requires an explicit streaming adapter.
                _ => return Err("This importer supports stored and LZMA UnityFS blocks; other codecs are not yet imported".into()),
            }
        }
        scratch.flush().map_err(text_error)?;
        if scratch.as_file().metadata().map_err(text_error)?.len() != expanded_bytes {
            return Err("Decoded bundle length mismatch".into());
        }
        let expanded = Region::from_file(scratch.path()).map_err(text_error)?;
        let mut files = Vec::new();
        let mut resources = Vec::new();
        for entry in &bundle.entries {
            let region = expanded
                .subregion(entry.offset, entry.size)
                .map_err(text_error)?;
            if entry.flags & 4 != 0 {
                if entry.size > 256 * 1024 * 1024 {
                    return Err("Serialized entry exceeds 256 MiB budget".into());
                }
                let file = SerializedFile::open_with_options(
                    region,
                    SerializedOpenOptions {
                        limits: SerializedParseLimits {
                            maximum_metadata_bytes: 64 * 1024 * 1024,
                            maximum_types: 4096,
                            maximum_objects: 200_000,
                            maximum_total_type_tree_nodes: 500_000,
                            maximum_total_string_buffer_bytes: 32 * 1024 * 1024,
                            ..Default::default()
                        },
                        bundle_version_hint: Some(bundle.header.common.unity_revision.clone()),
                        strict_unity_versions: true,
                        ..Default::default()
                    },
                )
                .map_err(text_error)?;
                files.push(LoadedSerializedFile {
                    path: entry.path.clone(),
                    file,
                });
            } else {
                resources.push(LoadedResource {
                    path: entry.path.clone(),
                    region,
                });
            }
        }
        let mut collection = AssetCollection::from_loaded_parts(files, resources);
        let limits = AssetLoadLimits {
            maximum_reference_index_entries: 300_000,
            maximum_resource_index_entries: 100_000,
            ..Default::default()
        };
        collection
            .rebuild_reference_index(limits)
            .map_err(text_error)?;
        collection
            .rebuild_resource_index(limits)
            .map_err(text_error)?;
        let mut containers: HashMap<String, Vec<Key>> = HashMap::new();
        let mut object_count = 0;
        for (fi, loaded) in collection.serialized_files().iter().enumerate() {
            object_count += loaded.file.objects.len();
            for (oi, object) in loaded
                .file
                .objects
                .iter()
                .enumerate()
                .filter(|(_, o)| o.class_id == 142)
            {
                let metadata = loaded
                    .file
                    .read_asset_bundle_metadata(
                        oi,
                        ContainerMetadataReadLimits {
                            maximum_container_entries: 100_000,
                            maximum_preload_references: 1_000_000,
                            ..Default::default()
                        },
                    )
                    .map_err(text_error)?;
                for e in metadata.container {
                    let target = resolve_object_reference(&collection, fi, e.asset)
                        .map_err(text_error)?
                        .ok_or("Null bundle container reference")?;
                    let key = normalize_container(&e.key)?;
                    let entries = containers.entry(key).or_default();
                    let target = (target.file_index, target.object.path_id);
                    if !entries.contains(&target) {
                        entries.push(target);
                    }
                }
                let _ = object;
            }
        }
        Ok(Self {
            collection,
            containers,
            textures: HashMap::new(),
            decoded_texture_bytes: 0,
            _scratch: scratch,
            unity_version: bundle.header.common.unity_revision.full_version,
            object_count,
            expanded_bytes,
        })
    }

    fn locate(&self, key: Key) -> ImportResult<(usize, usize)> {
        let target = resolve_object_reference(
            &self.collection,
            key.0,
            ObjectReference {
                file_id: 0,
                path_id: key.1,
            },
        )
        .map_err(text_error)?
        .ok_or("Null object reference")?;
        Ok((target.file_index, target.object_index))
    }
    fn reference(&self, fi: usize, ptr: ObjectReference) -> ImportResult<Key> {
        let target = resolve_object_reference(&self.collection, fi, ptr)
            .map_err(text_error)?
            .ok_or("Missing non-null object reference")?;
        Ok((target.file_index, target.object.path_id))
    }
    fn container(&self, path: &str, class: i32) -> ImportResult<Key> {
        let entries = self
            .containers
            .get(&normalize_container(path)?)
            .ok_or_else(|| format!("Bundle container {path:?} is absent"))?;
        let mut found = None;
        for &key in entries {
            let (f, o) = self.locate(key)?;
            if self.collection.serialized_files()[f].file.objects[o].class_id == class {
                if found.is_some() {
                    return Err(format!("Ambiguous class {class} at container {path:?}"));
                }
                found = Some(key);
            }
        }
        found.ok_or_else(|| format!("Container {path:?} has no class {class}"))
    }

    pub fn decode_texture(&mut self, path: &str) -> ImportResult<ImportedTexture> {
        let key = self.container(path, 28)?;
        self.texture(key)
    }
    fn texture(&mut self, key: Key) -> ImportResult<ImportedTexture> {
        if let Some(texture) = self.textures.get(&key) {
            return Ok(texture.clone());
        }
        if self.textures.len() >= 32 {
            return Err("Import exceeds 32 decoded textures".into());
        }
        let (fi, oi) = self.locate(key)?;
        let limits = TextureReadLimits {
            maximum_dimension: 4096,
            maximum_payload_bytes: 64 * 1024 * 1024,
            maximum_output_bytes: 64 * 1024 * 1024,
            maximum_decoder_working_bytes: 64 * 1024 * 1024,
            ..Default::default()
        };
        let source = read_texture2d(
            &self.collection,
            &self.collection.serialized_files()[fi].file,
            oi,
            limits,
        )
        .map_err(text_error)?;
        let size = source.width as usize * source.height as usize * 4;
        if self.decoded_texture_bytes + size > 64 * 1024 * 1024 {
            return Err("Cumulative decoded texture budget exceeds 64 MiB".into());
        }
        let mut image = source.decode_mip_rgba8(0, limits).map_err(text_error)?;
        self.decoded_texture_bytes += size;
        flip_rows(&mut image.pixels, image.width, image.height)?;
        let texture = ImportedTexture {
            id: format!("{}:{}:{}", self.unity_version, key.0, key.1),
            width: image.width,
            height: image.height,
            rgba: Arc::new(image.pixels),
        };
        if texture.id.len() > MAX_TEXTURE_ID_BYTES {
            return Err("Imported texture ID exceeds metadata budget".into());
        }
        self.textures.insert(key, texture.clone());
        Ok(texture)
    }

    fn material(&mut self, key: Key) -> ImportResult<ImportedMaterial> {
        let (fi, oi) = self.locate(key)?;
        let material = read_material(
            &self.collection.serialized_files()[fi].file,
            oi,
            MaterialReadLimits {
                maximum_object_bytes: 1024 * 1024,
                maximum_string_bytes: 4096,
                maximum_total_string_bytes: 64 * 1024,
                maximum_array_elements: 4096,
            },
        )
        .map_err(text_error)?;
        let color = material
            .saved_properties
            .colors
            .iter()
            .find(|p| p.name == "_Color")
            .map_or([1.; 4], |p| p.value);
        let shader = if material.shader.is_null() {
            "<null>".into()
        } else {
            let s = self.reference(fi, material.shader)?;
            let (f, o) = self.locate(s)?;
            let value = self.tree(f, o)?;
            string_field(field(&value, "m_ParsedForm").unwrap_or(&value), "m_Name")
                .unwrap_or("<unnamed>")
                .to_owned()
        };
        let env = material
            .saved_properties
            .texture_environments
            .iter()
            .find(|p| p.name == "_MainTex");
        let (uv_scale, uv_offset, texture) = if let Some(env) = env {
            let texture = if env.value.texture.is_null() {
                None
            } else {
                Some(self.texture(self.reference(fi, env.value.texture)?)?)
            };
            (env.value.scale, env.value.offset, texture)
        } else {
            ([1.; 2], [0.; 2], None)
        };
        Ok(ImportedMaterial {
            name: material.name,
            shader,
            color,
            uv_scale,
            uv_offset,
            texture,
        })
    }

    fn tree(&self, fi: usize, oi: usize) -> ImportResult<TypeValue> {
        self.collection.serialized_files()[fi]
            .file
            .read_type_tree_value_with_limits(
                oi,
                TypeTreeReadLimits {
                    maximum_depth: 64,
                    maximum_values: 100_000,
                    maximum_array_elements: 50_000,
                    maximum_string_bytes: 4096,
                    maximum_materialized_bytes: 16 * 1024 * 1024,
                    ..Default::default()
                },
            )
            .map_err(text_error)
    }

    /// Import an original map object using SDK LevelObject instantiation rules.
    /// This deliberately replaces the prefab root pose; generic model previews,
    /// attachments and animation must choose their own root transform policy.
    /// `intact_rubble` applies the fresh DESTROY object's SDK state (255): only
    /// root and Sections/Section_0..7 Alive/Dead branches are toggled.
    /// The caller must first verify this installation with
    /// [`verify_ladder_contract`] before interpreting its numeric ladder tags.
    pub fn import_level_object_prefab(
        &mut self,
        path: &str,
        intact_rubble: bool,
    ) -> ImportResult<ImportedPrefab> {
        self.import_prefab(path, intact_rubble, true)
    }

    /// Rigid items use only albedo, UVs and vertex normals. Do not construct
    /// a tangent frame for these unlit materials. Some legacy meshes have
    /// parallel normals and tangents. World model admission remains strict.
    pub fn import_item_prefab(&mut self, path: &str) -> ImportResult<ImportedPrefab> {
        self.import_prefab(path, false, false)
    }

    fn import_prefab(
        &mut self,
        path: &str,
        intact_rubble: bool,
        derive_tangents: bool,
    ) -> ImportResult<ImportedPrefab> {
        surfaces::validate_file_catalog(
            self.collection
                .serialized_files()
                .iter()
                .map(|file| file.path.as_str()),
        )?;
        let root = self.container(path, 1)?;
        let mut pending = vec![(root, identity(), RubbleScope::Other)];
        let mut visited = HashSet::new();
        let mut nodes = Vec::new();
        let mut excluded_lod_renderers = HashSet::new();
        let mut out = ImportedPrefab::default();
        while let Some((key, parent, parent_scope)) = pending.pop() {
            if !visited.insert(key) {
                return Err("Prefab contains a duplicate/cyclic Transform reference".into());
            }
            if visited.len() > MAX_PREFAB_NODES {
                return Err("Prefab exceeds 4096 nodes".into());
            }
            let (fi, oi) = self.locate(key)?;
            let file = &self.collection.serialized_files()[fi].file;
            let game = read_game_object(file, oi, scene_limits()).map_err(text_error)?;
            let tree = self.tree(fi, oi)?;
            let authored_active =
                !matches!(field(&tree, "m_IsActive"), Some(TypeValue::Boolean(false)));
            if !intact_rubble_active(intact_rubble, parent_scope, &game.name, authored_active) {
                continue;
            }
            let scope = if key == root {
                RubbleScope::Root
            } else {
                rubble_child_scope(parent_scope, &game.name)
            };
            let mut transform = None;
            let mut components = Vec::new();
            for component in game.components {
                let key = self.reference(fi, component.component)?;
                let (f, o) = self.locate(key)?;
                let file = &self.collection.serialized_files()[f].file;
                match file.objects[o].class_id {
                    4 => {
                        transform = Some((
                            f,
                            read_transform(file, o, scene_limits()).map_err(text_error)?,
                        ))
                    }
                    _ => components.push((key, file.objects[o].class_id)),
                }
            }
            let (tfi, transform) = transform.ok_or("Prefab GameObject has no Transform")?;
            let (local, use_placement_scale) = prefab_transform(
                key == root,
                [
                    transform.local_position.x,
                    transform.local_position.y,
                    transform.local_position.z,
                ],
                [
                    transform.local_rotation.x,
                    transform.local_rotation.y,
                    transform.local_rotation.z,
                    transform.local_rotation.w,
                ],
                [
                    transform.local_scale.x,
                    transform.local_scale.y,
                    transform.local_scale.z,
                ],
            )?;
            if key == root {
                out.use_placement_scale = use_placement_scale;
            }
            let world = multiply(parent, local);
            if world.iter().flatten().any(|value| !value.is_finite()) {
                return Err("Non-finite composed prefab transform".into());
            }
            for child in transform.children {
                let k = self.reference(tfi, child)?;
                let (f, o) = self.locate(k)?;
                let child = read_transform(
                    &self.collection.serialized_files()[f].file,
                    o,
                    scene_limits(),
                )
                .map_err(text_error)?;
                pending.push((
                    self.reference(f, child.component.game_object)?,
                    world,
                    scope,
                ));
            }
            for &(k, class) in &components {
                if class == 205 {
                    let (f, o) = self.locate(k)?;
                    let value = self.tree(f, o)?;
                    if let Some(TypeValue::Array(lods)) = field(&value, "m_LODs") {
                        for lod in lods.iter().skip(1) {
                            if let Some(TypeValue::Array(renderers)) = field(lod, "renderers") {
                                for r in renderers {
                                    if let Some(p) = pointer(field(r, "renderer").unwrap_or(r))
                                        && !p.is_null()
                                    {
                                        excluded_lod_renderers.insert(self.reference(f, p)?);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let tag_id = field(&tree, "m_Tag")
                .and_then(integer_value)
                .and_then(|v| u16::try_from(v).ok())
                .ok_or("GameObject tag ID is missing or invalid")?;
            nodes.push((key, game.name, world, components, tag_id, game.layer));
        }
        let mut geometry_budget = geometry_budget::GeometryBudget::default();
        let mut surface_budget = surfaces::SurfaceBudget::default();
        let mut query_budget = surfaces::query::QueryBudget::default();
        for (owner, name, world, components, tag_id, layer) in nodes {
            let mut mesh = None;
            let mut renderer = None;
            for (k, class) in &components {
                let (f, o) = self.locate(*k)?;
                let file = &self.collection.serialized_files()[f].file;
                match class {
                    33 => {
                        let filter =
                            read_mesh_filter(file, o, scene_limits()).map_err(text_error)?;
                        if !filter.mesh.is_null() {
                            mesh = Some(self.reference(f, filter.mesh)?);
                        }
                    }
                    23 if !excluded_lod_renderers.contains(k) => {
                        let r = read_mesh_renderer(
                            file,
                            o,
                            RendererReadLimits {
                                maximum_object_bytes: 1024 * 1024,
                                maximum_materials: 256,
                                ..Default::default()
                            },
                        )
                        .map_err(text_error)?;
                        if r.renderer.enabled {
                            renderer = Some((f, r.renderer));
                        }
                    }
                    65 => {
                        let v = self.surface_tree(*k)?;
                        if matches!(field(&v, "m_Enabled"), Some(TypeValue::Boolean(false))) {
                            continue;
                        }
                        let center = vec3_field(&v, "m_Center")?;
                        if center.iter().any(|value| !value.is_finite()) {
                            return Err("Non-finite BoxCollider center".into());
                        }
                        let size = vec3_field(&v, "m_Size")?;
                        if size.iter().any(|v| !v.is_finite() || *v < 0.) {
                            return Err("Invalid box collider size".into());
                        }
                        if layer == LADDER_LAYER {
                            // RayMasks.CHARACTER_CONTROLLER_MOVE excludes this
                            // layer. RayMasks.LADDER_INTERACT can query triggers.
                            if tag_id == LADDER_TAG_ID {
                                if out.ladders.len() >= 1024 {
                                    return Err("Prefab exceeds 1024 ladder volumes".into());
                                }
                                out.ladders
                                    .push(ladder_volume(world, center, size, k.1, tag_id, layer)?);
                            } else {
                                out.diagnostics.push(format!(
                                    "{name}: Ladder layer collider has unsupported tag {tag_id}"
                                ));
                            }
                            continue;
                        }
                        if matches!(field(&v, "m_IsTrigger"), Some(TypeValue::Boolean(true))) {
                            continue;
                        }
                        if out.boxes.len() >= 10_000 {
                            return Err("Prefab exceeds 10000 box colliders".into());
                        }
                        let surface = self.collider_surface(
                            *k,
                            &v,
                            surfaces::CollisionRange::Box {
                                ordinal: out.boxes.len(),
                            },
                        )?;
                        surface_budget.charge(&surface)?;
                        let query = surfaces::query::ColliderQueryRecord {
                            collider: surface.collider.clone(),
                            collision: surface.collision.clone(),
                            query: self.collider_query(
                                *k,
                                &v,
                                surfaces::query::QueryContext {
                                    owner,
                                    root,
                                    intact_rubble,
                                },
                                &mut query_budget,
                            )?,
                        };
                        surface_budget.charge_query(&query)?;
                        let corners: [[f32; 3]; 8] = std::array::from_fn(|bits| {
                            point(
                                world,
                                std::array::from_fn(|axis| {
                                    center[axis]
                                        + size[axis]
                                            * if bits & (1 << axis) == 0 { -0.5 } else { 0.5 }
                                }),
                            )
                        });
                        if corners.iter().flatten().any(|value| !value.is_finite()) {
                            return Err("Non-finite transformed BoxCollider".into());
                        }
                        out.boxes.push(corners);
                        out.collider_surfaces.push(surface);
                        out.collider_queries.push(query);
                    }
                    64 => {
                        if layer == LADDER_LAYER {
                            out.diagnostics.push(format!(
                                "{name}: Ladder MeshCollider query volume is not yet supported"
                            ));
                            continue;
                        }
                        let v = self.surface_tree(*k)?;
                        if matches!(field(&v, "m_Enabled"), Some(TypeValue::Boolean(false)))
                            || matches!(field(&v, "m_IsTrigger"), Some(TypeValue::Boolean(true)))
                        {
                            continue;
                        }
                        if matches!(field(&v, "m_Convex"), Some(TypeValue::Boolean(true))) {
                            out.diagnostics.push(format!(
                                "{name}: convex mesh collider hull cooking not implemented"
                            ));
                            continue;
                        }
                        let ptr = field(&v, "m_Mesh")
                            .and_then(pointer)
                            .ok_or("Missing mesh collider mesh reference")?;
                        if ptr.is_null() {
                            continue;
                        }
                        let key = self.reference(f, ptr)?;
                        let triangle_begin = out.triangles.len();
                        let (mf, mo) = self.locate(key)?;
                        mesh_preflight::check(
                            &self.collection.serialized_files()[mf].file,
                            mo,
                            mesh_limits(),
                        )?;
                        let mesh = unity_rs_core::mesh::read_mesh_with_collection(
                            &self.collection,
                            &self.collection.serialized_files()[mf].file,
                            mo,
                            mesh_limits(),
                        )
                        .map_err(text_error)?;
                        geometry_budget.charge_collider(&mesh)?;
                        let positions: Vec<_> =
                            mesh.vertices.into_iter().map(|p| point(world, p)).collect();
                        if positions.iter().flatten().any(|value| !value.is_finite()) {
                            return Err("Non-finite transformed collider mesh".into());
                        }
                        for sub in mesh.sub_meshes {
                            if sub.indices.len() % 3 != 0 {
                                return Err("Non-triangle mesh collider".into());
                            }
                            if out.triangles.len() + sub.indices.len() / 3 > 200_000 {
                                return Err("Prefab collider exceeds 200000 triangles".into());
                            }
                            for t in sub.indices.as_chunks::<3>().0 {
                                let mut triangle = [[0.; 3]; 3];
                                for (i, index) in t.iter().enumerate() {
                                    triangle[i] = *positions
                                        .get(*index as usize)
                                        .ok_or("Invalid collider mesh index")?;
                                }
                                out.triangles.push(triangle);
                            }
                        }
                        let surface = self.collider_surface(
                            *k,
                            &v,
                            surfaces::CollisionRange::Mesh {
                                triangles: [triangle_begin, out.triangles.len()],
                            },
                        )?;
                        surface_budget.charge(&surface)?;
                        let query = surfaces::query::ColliderQueryRecord {
                            collider: surface.collider.clone(),
                            collision: surface.collision.clone(),
                            query: self.collider_query(
                                *k,
                                &v,
                                surfaces::query::QueryContext {
                                    owner,
                                    root,
                                    intact_rubble,
                                },
                                &mut query_budget,
                            )?,
                        };
                        surface_budget.charge_query(&query)?;
                        out.collider_surfaces.push(surface);
                        out.collider_queries.push(query);
                    }
                    135 | 136 => out
                        .diagnostics
                        .push(format!("{name}: sphere/capsule Collider not yet converted")),
                    137 => out.diagnostics.push(format!(
                        "{name}: skinned renderer requires the animation import stage"
                    )),
                    _ => {}
                }
            }
            if let (Some(mesh), Some((rfi, renderer))) = (mesh, renderer) {
                let (f, o) = self.locate(mesh)?;
                mesh_preflight::check(
                    &self.collection.serialized_files()[f].file,
                    o,
                    mesh_limits(),
                )?;
                let geometry = read_mesh_geometry_with_collection(
                    &self.collection,
                    &self.collection.serialized_files()[f].file,
                    o,
                    mesh_limits(),
                )
                .map_err(text_error)?;
                // Charge all decoded arrays and projected retained copies BEFORE
                // transformation allocations, material decoding or submesh clones.
                let expected_authored_bytes = geometry_budget.charge(&geometry, name.len())?;
                if geometry
                    .mesh
                    .vertices
                    .iter()
                    .flatten()
                    .any(|v| !v.is_finite())
                {
                    return Err("Non-finite source mesh position".into());
                }
                if geometry.mesh.uv0.as_ref().is_some_and(|uv| {
                    uv.len() != geometry.mesh.vertices.len()
                        || uv.iter().flatten().any(|v| !v.is_finite())
                }) {
                    return Err("Malformed or non-finite legacy mesh UV0".into());
                }
                let mut channels = geometry.channels;
                let authored = Arc::new(
                    ImportedVertexChannels {
                        tangents: channels.tangents.take().map(retain_attribute),
                        uv0: channels.uvs[0].take().map(retain_attribute),
                        uv1: channels.uvs[1].take().map(retain_attribute),
                        colors: channels.colors.take().map(retain_attribute),
                        prefab_tangents: None,
                    }
                    .validated(
                        geometry.mesh.vertices.len(),
                        if derive_tangents {
                            geometry.mesh.normals.as_deref()
                        } else {
                            None
                        },
                        std::array::from_fn(|c| std::array::from_fn(|r| world[c][r])),
                    )?,
                );
                let reserved = if !derive_tangents
                    && authored.tangents.is_some()
                    && geometry.mesh.normals.is_some()
                {
                    geometry.mesh.vertices.len() * size_of::<[f32; 4]>()
                } else {
                    0
                };
                if authored.retained_bytes()? + reserved != expected_authored_bytes {
                    return Err(
                        "Authored mesh channels differ from the retained memory plan".into(),
                    );
                }
                drop(channels);
                if authored.tangents.is_some() && geometry.mesh.normals.is_none() {
                    out.diagnostics.push(format!("{name}: authored tangents retained in mesh-local space; prefab tangent basis unavailable without authored normals"));
                }
                let positions: Vec<_> = geometry
                    .mesh
                    .vertices
                    .iter()
                    .map(|p| point(world, *p))
                    .collect();
                if positions.iter().flatten().any(|v| !v.is_finite()) {
                    return Err("Non-finite transformed mesh".into());
                }
                let normals = match geometry.mesh.normals {
                    Some(normals) => {
                        if normals.len() != positions.len() {
                            return Err("Mesh normal count differs from vertex count".into());
                        }
                        let transform = NormalTransform::from_columns(std::array::from_fn(|c| {
                            std::array::from_fn(|r| world[c][r])
                        }))?;
                        Some(
                            normals
                                .into_iter()
                                .map(|normal| transform.apply(normal))
                                .collect::<ImportResult<Vec<_>>>()?,
                        )
                    }
                    None => {
                        out.diagnostics.push(format!(
                            "{name}: original mesh has no vertex normals; preview uses face normals"
                        ));
                        None
                    }
                };
                let uv = geometry
                    .mesh
                    .uv0
                    .unwrap_or_else(|| vec![[0.; 2]; positions.len()]);
                let colors = if let Some(c) = &authored.colors {
                    (0..positions.len())
                        .map(|i| {
                            std::array::from_fn(|j| {
                                if j < c.dimension {
                                    c.values[i * c.dimension + j]
                                } else {
                                    1.
                                }
                            })
                        })
                        .collect()
                } else {
                    vec![[1.; 4]; positions.len()]
                };
                for (slot, sub) in geometry.mesh.sub_meshes.into_iter().enumerate() {
                    let ptr = *renderer
                        .materials
                        .get(slot)
                        .ok_or("Mesh material slot is unresolved")?;
                    let material = self.material(self.reference(rfi, ptr)?)?;
                    out.diagnostics.push(format!(
                        "{name}: shader {:?} uses base-color preview; lighting/specular/decal parity is unverified",
                        material.shader
                    ));
                    out.primitives.push(ImportedPrimitive {
                        name: format!("{name}/{}", geometry.mesh.name),
                        positions: positions.clone(),
                        normals: normals.clone(),
                        authored: Arc::clone(&authored),
                        uv: uv.clone(),
                        colors: colors.clone(),
                        indices: sub.indices,
                        material,
                    });
                }
            }
        }
        out.diagnostics.sort();
        out.diagnostics.dedup();
        surfaces::validate_ranges(&out.collider_surfaces, out.boxes.len(), out.triangles.len())?;
        surfaces::query::validate_query_links(&out.collider_surfaces, &out.collider_queries)?;
        Ok(out)
    }
}

fn normalize_container(path: &str) -> ImportResult<String> {
    if path.len() > 4096
        || path.contains('\\')
        || path.contains(':')
        || path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err("Invalid bundle container path".into());
    }
    Ok(path.to_ascii_lowercase())
}
fn spool_lzma(mut input: impl Read, expected: u64, output: &mut impl Write) -> ImportResult<()> {
    if expected > MAX_EXPANDED {
        return Err("LZMA decoded disk budget exceeded".into());
    }
    let mut props = [0; 5];
    input.read_exact(&mut props).map_err(text_error)?;
    let dict = u32::from_le_bytes(props[1..5].try_into().map_err(text_error)?);
    let memory = lzma_rust2::lzma_get_memory_usage_by_props(dict, props[0]).map_err(text_error)?;
    if u64::from(memory) * 1024 > MAX_BLOCK_RAM {
        return Err("LZMA dictionary exceeds 64 MiB decoder budget".into());
    }
    let decoder = lzma_rust2::LzmaReader::new_with_props(input, expected, props[0], dict, None)
        .map_err(text_error)?;
    let mut bounded = decoder.take(expected + 1);
    let actual = std::io::copy(&mut bounded, output).map_err(text_error)?;
    if actual != expected {
        return Err("LZMA decoded length mismatch".into());
    }
    Ok(())
}
fn scene_limits() -> SceneReadLimits {
    SceneReadLimits {
        maximum_string_bytes: 4096,
        maximum_game_object_components: 256,
        maximum_transform_children: 4096,
        maximum_reference_bytes: 1024 * 1024,
    }
}
fn mesh_limits() -> MeshReadLimits {
    MeshReadLimits {
        maximum_object_bytes: 32 * 1024 * 1024,
        maximum_vertices: MAX_PREFAB_VERTICES,
        maximum_indices: 600_000,
        maximum_sub_meshes: 256,
        maximum_string_bytes: 4096,
        maximum_total_string_bytes: 64 * 1024,
        maximum_bones: 4096,
        maximum_skin_weights: MAX_PREFAB_VERTICES,
        maximum_blend_shape_vertices: MAX_PREFAB_VERTICES,
        maximum_blend_shape_frames: 4096,
        maximum_blend_shape_channels: 4096,
        maximum_array_elements: 600_000,
        maximum_channels: 16,
        maximum_compressed_data_bytes: 32 * 1024 * 1024,
        maximum_auxiliary_bytes: 32 * 1024 * 1024,
        maximum_vertex_data_bytes: 32 * 1024 * 1024,
        maximum_decoded_bytes: 64 * 1024 * 1024,
        maximum_output_bytes: 64 * 1024 * 1024,
    }
}
fn retain_attribute(attribute: MeshVertexAttribute) -> VertexAttribute {
    VertexAttribute {
        dimension: attribute.dimension,
        values: attribute.values,
    }
}
fn field<'a>(value: &'a TypeValue, name: &str) -> Option<&'a TypeValue> {
    if let TypeValue::Object(fields) = value {
        fields.iter().find(|p| p.name == name).map(|p| &p.value)
    } else {
        None
    }
}
fn string_field<'a>(value: &'a TypeValue, name: &str) -> Option<&'a str> {
    if let Some(TypeValue::String(s)) = field(value, name) {
        Some(s)
    } else {
        None
    }
}
fn vec3_field(value: &TypeValue, name: &str) -> ImportResult<[f32; 3]> {
    let v = field(value, name).ok_or_else(|| format!("Missing {name}"))?;
    let mut out = [0.; 3];
    for (i, name) in ["x", "y", "z"].iter().enumerate() {
        out[i] = field(v, name)
            .and_then(TypeValue::as_f64)
            .ok_or("Invalid vector field")? as f32;
    }
    Ok(out)
}
fn pointer(value: &TypeValue) -> Option<ObjectReference> {
    let signed = |v: &TypeValue| match v {
        TypeValue::Signed(i) => Some(*i),
        TypeValue::Unsigned(i) => i64::try_from(*i).ok(),
        _ => None,
    };
    Some(ObjectReference {
        file_id: i32::try_from(signed(field(value, "m_FileID")?)?).ok()?,
        path_id: signed(field(value, "m_PathID")?)?,
    })
}
fn integer_value(value: &TypeValue) -> Option<i64> {
    match value {
        TypeValue::Signed(v) => Some(*v),
        TypeValue::Unsigned(v) => i64::try_from(*v).ok(),
        _ => None,
    }
}
fn ladder_volume(
    world: Matrix,
    center: [f32; 3],
    size: [f32; 3],
    source_path_id: i64,
    tag_id: u16,
    layer: i32,
) -> ImportResult<ImportedLadder> {
    if center.iter().any(|v| !v.is_finite()) || size.iter().any(|v| !v.is_finite() || *v <= 0.) {
        return Err("Ladder BoxCollider has non-finite or non-positive dimensions".into());
    }
    let anchor = point(world, [0.; 3]);
    let corners = std::array::from_fn(|bits| {
        point(
            world,
            std::array::from_fn(|axis| {
                center[axis] + size[axis] * if bits & (1 << axis) == 0 { -0.5 } else { 0.5 }
            }),
        )
    });
    if anchor
        .iter()
        .chain(corners.iter().flatten())
        .any(|v| !v.is_finite())
    {
        return Err("Non-finite transformed ladder volume".into());
    }
    Ok(ImportedLadder {
        anchor,
        corners,
        source_path_id,
        tag_id,
        layer,
    })
}
fn identity() -> Matrix {
    [
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ]
}
fn multiply(a: Matrix, b: Matrix) -> Matrix {
    std::array::from_fn(|col| {
        std::array::from_fn(|row| (0..4).map(|k| a[k][row] * b[col][k]).sum())
    })
}
fn point(m: Matrix, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r])
}

/// A direction transform, separate from positions: translation has no effect.
/// f64 intermediates retain non-uniform scales without a determinant cutoff
/// that would incorrectly reject a small but invertible object.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NormalTransform([[f64; 3]; 3]);

impl NormalTransform {
    pub(crate) fn from_columns(columns: [[f32; 3]; 3]) -> ImportResult<Self> {
        if columns.iter().flatten().any(|v| !v.is_finite()) {
            return Err("Non-finite mesh normal transform".into());
        }
        let [a, b, c] = columns.map(|v| v.map(f64::from));
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let cofactor = [cross(b, c), cross(c, a), cross(a, b)];
        let determinant: f64 = a.iter().zip(cofactor[0]).map(|(a, b)| a * b).sum();
        if determinant == 0.0 || !determinant.is_finite() {
            return Err("Singular mesh normal transform".into());
        }
        let inverse_transpose = cofactor.map(|column| column.map(|v| v / determinant));
        if inverse_transpose.iter().flatten().any(|v| !v.is_finite()) {
            return Err("Non-finite inverse-transpose mesh normal transform".into());
        }
        Ok(Self(inverse_transpose))
    }

    pub(crate) fn apply(&self, normal: [f32; 3]) -> ImportResult<[f32; 3]> {
        if normal.iter().any(|v| !v.is_finite()) || normal.iter().all(|v| *v == 0.0) {
            return Err("Original mesh contains a zero or non-finite vertex normal".into());
        }
        let transformed: [f64; 3] = std::array::from_fn(|row| {
            (0..3)
                .map(|column| self.0[column][row] * f64::from(normal[column]))
                .sum()
        });
        let length = transformed.iter().map(|v| v * v).sum::<f64>().sqrt();
        if length == 0.0 || !length.is_finite() {
            return Err("Original vertex normal cannot be transformed safely".into());
        }
        Ok(transformed.map(|v| (v / length) as f32))
    }
}
/// U3 SDK c8f74c4, ObjectAsset.validateModel and LevelObject constructor:
/// Instantiate(prefab, point, rotation) REPLACES root position/rotation.
/// Root scale is replaced only if every authored component is within 0.01 of 1.
/// Descendant transforms remain authored. Applying the full prefab root and
/// then the map TRS would rotate/translate original objects twice.
fn prefab_transform(
    is_root: bool,
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
) -> ImportResult<(Matrix, bool)> {
    if !is_root {
        return Ok((trs(position, rotation, scale)?, false));
    }
    if scale.iter().any(|v| !v.is_finite()) {
        return Err("Non-finite prefab root scale".into());
    }
    let use_placement_scale = scale.iter().all(|v| (*v - 1.).abs() <= 0.01);
    let retained_scale = if use_placement_scale { [1.; 3] } else { scale };
    Ok((
        trs([0.; 3], [0., 0., 0., 1.], retained_scale)?,
        use_placement_scale,
    ))
}
fn trs(p: [f32; 3], q: [f32; 4], s: [f32; 3]) -> ImportResult<Matrix> {
    if p.iter().chain(&q).chain(&s).any(|v| !v.is_finite()) {
        return Err("Non-finite prefab transform".into());
    }
    let len = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !len.is_finite() || len < 0.0001 {
        return Err("Invalid prefab quaternion".into());
    }
    let [x, y, z, w] = q.map(|v| v / len);
    Ok([
        [
            (1. - 2. * (y * y + z * z)) * s[0],
            2. * (x * y + z * w) * s[0],
            2. * (x * z - y * w) * s[0],
            0.,
        ],
        [
            2. * (x * y - z * w) * s[1],
            (1. - 2. * (x * x + z * z)) * s[1],
            2. * (y * z + x * w) * s[1],
            0.,
        ],
        [
            2. * (x * z + y * w) * s[2],
            2. * (y * z - x * w) * s[2],
            (1. - 2. * (x * x + y * y)) * s[2],
            0.,
        ],
        [p[0], p[1], p[2], 1.],
    ])
}
fn flip_rows(pixels: &mut [u8], width: u32, height: u32) -> ImportResult<()> {
    let stride = width as usize * 4;
    if pixels.len() != stride * height as usize {
        return Err("Decoded texture length mismatch".into());
    }
    for y in 0..height as usize / 2 {
        let (a, b) = pixels.split_at_mut((height as usize - 1 - y) * stride);
        a[y * stride..(y + 1) * stride].swap_with_slice(&mut b[..stride]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normal_inverse_transpose_preserves_the_plane_under_hierarchy_shear() {
        let parent = trs([37., -19., 41.], [0., 0., 0., 1.], [2., 1., 1.]).unwrap();
        let half_angle = std::f32::consts::FRAC_PI_8;
        let child = trs(
            [-7., 13., 5.],
            [0., 0., half_angle.sin(), half_angle.cos()],
            [1.; 3],
        )
        .unwrap();
        let world = multiply(parent, child);
        let linear = std::array::from_fn(|c| std::array::from_fn(|r| world[c][r]));
        let transform = NormalTransform::from_columns(linear).unwrap();
        let actual = transform.apply([1., 0., 0.]).unwrap();
        // A Z45 child below X2 parent scale produces shear. Its transformed
        // X-plane normal is (1,2,0)/sqrt(5), not the transformed position vector.
        let expected = [1. / 5_f32.sqrt(), 2. / 5_f32.sqrt(), 0.];
        for axis in 0..3 {
            assert!((actual[axis] - expected[axis]).abs() < 1e-6);
        }
        let tangent = std::array::from_fn::<_, 3, _>(|axis| {
            point(world, [0., 1., 0.])[axis] - point(world, [0.; 3])[axis]
        });
        assert!(
            actual
                .iter()
                .zip(tangent)
                .map(|(a, b)| a * b)
                .sum::<f32>()
                .abs()
                < 1e-5
        );
        let translation_free = multiply(
            trs([0.; 3], [0., 0., 0., 1.], [2., 1., 1.]).unwrap(),
            trs(
                [0.; 3],
                [0., 0., half_angle.sin(), half_angle.cos()],
                [1.; 3],
            )
            .unwrap(),
        );
        let transform = NormalTransform::from_columns(std::array::from_fn(|c| {
            std::array::from_fn(|r| translation_free[c][r])
        }))
        .unwrap();
        assert_eq!(transform.apply([1., 0., 0.]).unwrap(), actual);
    }

    #[test]
    fn normal_transform_handles_reflection_and_small_scales_but_rejects_bad_data() {
        let transform =
            NormalTransform::from_columns([[-1., 0., 0.], [0., 2., 0.], [0., 0., 3.]]).unwrap();
        let actual = transform.apply([1., 1., 0.]).unwrap();
        assert!((actual[0] + 2. / 5_f32.sqrt()).abs() < 1e-6);
        assert!((actual[1] - 1. / 5_f32.sqrt()).abs() < 1e-6);
        let small =
            NormalTransform::from_columns([[1e-20, 0., 0.], [0., 1e-20, 0.], [0., 0., 1e-20]])
                .unwrap();
        assert_eq!(small.apply([0., 1., 0.]).unwrap(), [0., 1., 0.]);
        assert!(transform.apply([0.; 3]).is_err());
        assert!(transform.apply([f32::INFINITY, 0., 0.]).is_err());
        assert!(NormalTransform::from_columns([[0.; 3]; 3]).is_err());
        assert!(NormalTransform::from_columns([[f32::NAN; 3]; 3]).is_err());
    }

    #[test]
    fn transforms_compose_in_unity_order() {
        let parent = trs([10., 2., 3.], [0., 0., 0., 1.], [2.; 3]).unwrap();
        let child = trs([1., 0., 0.], [0., 0., 0., 1.], [1.; 3]).unwrap();
        assert_eq!(point(multiply(parent, child), [1., 2., 3.]), [14., 6., 9.]);
        let rotation = trs(
            [0.; 3],
            [
                0.,
                std::f32::consts::FRAC_1_SQRT_2,
                0.,
                std::f32::consts::FRAC_1_SQRT_2,
            ],
            [1.; 3],
        )
        .unwrap();
        let p = point(rotation, [0., 0., 1.]);
        assert!((p[0] - 1.).abs() < 1e-5 && p[2].abs() < 1e-5);
    }
    #[test]
    fn sdk_instantiation_replaces_root_pose_but_keeps_descendant_pose() {
        let quarter_turn = [
            0.,
            std::f32::consts::FRAC_1_SQRT_2,
            0.,
            std::f32::consts::FRAC_1_SQRT_2,
        ];
        let (root, use_scale) =
            prefab_transform(true, [37., 96., -411.], quarter_turn, [1.009, 1., 1.]).unwrap();
        assert!(use_scale);
        let (child, _) = prefab_transform(false, [1., 2., 3.], [0., 0., 0., 1.], [2.; 3]).unwrap();
        let placement = trs([10., 30., 20.], quarter_turn, [3.; 3]).unwrap();
        let actual = point(multiply(placement, multiply(root, child)), [1., 0., 0.]);
        // Child gives [3,2,3]; map scale [3,3,3] then Y rotation and placement.
        let expected = [19., 36., 11.];
        for i in 0..3 {
            assert!((actual[i] - expected[i]).abs() < 1e-4);
        }
        let (root, use_scale) =
            prefab_transform(true, [37., 96., -411.], quarter_turn, [2., 3., 4.]).unwrap();
        assert!(!use_scale);
        // Placement scale is ignored by the caller when this flag is false.
        let placement = trs([10., 30., 20.], quarter_turn, [1.; 3]).unwrap();
        let actual = point(multiply(placement, multiply(root, child)), [1., 0., 0.]);
        let expected = [22., 36., 14.];
        for i in 0..3 {
            assert!((actual[i] - expected[i]).abs() < 1e-4);
        }
        assert!(prefab_transform(true, [0.; 3], [0., 0., 0., 1.], [f32::NAN; 3]).is_err());
    }
    #[test]
    fn intact_rubble_overrides_only_sdk_root_and_section_state_branches() {
        let root = RubbleScope::Root;
        assert!(intact_rubble_active(true, root, "Alive", false));
        assert!(!intact_rubble_active(true, root, "Dead", true));
        let sections = rubble_child_scope(root, "Sections");
        assert_eq!(sections, RubbleScope::Sections);
        for index in 0..8 {
            let section = rubble_child_scope(sections, &format!("Section_{index}"));
            assert_eq!(section, RubbleScope::Section);
            assert!(intact_rubble_active(true, section, "Alive", false));
            assert!(!intact_rubble_active(true, section, "Dead", true));
        }
        let unrelated = rubble_child_scope(root, "Decoration");
        assert_eq!(unrelated, RubbleScope::Other);
        assert!(intact_rubble_active(true, unrelated, "Dead", true));
        assert!(!intact_rubble_active(true, unrelated, "Alive", false));
        assert!(intact_rubble_active(false, root, "Dead", true));
        assert!(!intact_rubble_active(false, root, "Alive", false));
        assert!(intact_rubble_active(true, sections, "Dead", true));
        assert_eq!(
            rubble_child_scope(sections, "Section_8"),
            RubbleScope::Other
        );
        assert_eq!(
            rubble_child_scope(sections, "Section_00"),
            RubbleScope::Other
        );
        assert_eq!(
            rubble_child_scope(unrelated, "Section_0"),
            RubbleScope::Other
        );
        assert!(intact_rubble_active(true, root, "dead", true));
    }
    #[test]
    fn invalid_container_and_transform_fail() {
        for p in ["../test", "/root", "Assets\\File", "a:/foo", "a//b"] {
            assert!(normalize_container(p).is_err());
        }
        assert_eq!(
            normalize_container("Assets/Core/Foo.prefab").unwrap(),
            "assets/core/foo.prefab"
        );
        assert!(trs([0.; 3], [0.; 4], [1.; 3]).is_err());
        assert!(trs([f32::NAN; 3], [0., 0., 0., 1.], [1.; 3]).is_err());
        // A finite quaternion whose f32 norm overflows must not turn into identity.
        assert!(trs([0.; 3], [1e30, 0., 0., 1e30], [1.; 3]).is_err());
    }
    #[test]
    fn lzma_limits_are_checked_before_decode() {
        assert!(spool_lzma(&[][..], MAX_EXPANDED + 1, &mut Vec::new()).is_err());
        let header = [93, 0xff, 0xff, 0xff, 0x7f];
        assert!(
            spool_lzma(&header[..], 4, &mut Vec::new())
                .unwrap_err()
                .contains("budget")
        );
        assert!(spool_lzma(&[0u8; 2][..], 4, &mut Vec::new()).is_err());
    }
    #[test]
    fn image_rows_flip_once() {
        let mut p = vec![1, 2, 3, 4, 5, 6, 7, 8];
        flip_rows(&mut p, 1, 2).unwrap();
        assert_eq!(p, [5, 6, 7, 8, 1, 2, 3, 4]);
        assert!(flip_rows(&mut p, 2, 2).is_err());
    }
    #[test]
    fn ladder_uses_original_box_and_transform_anchor_with_bit_ordered_axes() {
        let matrix = trs([5., 7., 9.], [0., 0., 0., 1.], [2., 3., 4.]).unwrap();
        let ladder = ladder_volume(matrix, [1., 2., 3.], [2., 4., 6.], 123, 20017, 25).unwrap();
        assert_eq!(ladder.anchor, [5., 7., 9.]);
        // Collider center [7,13,21] differs from the Transform attachment anchor.
        assert_eq!(ladder.corners[0], [5., 7., 9.]);
        assert_eq!(ladder.corners[1], [9., 7., 9.]);
        assert_eq!(ladder.corners[2], [5., 19., 9.]);
        assert_eq!(ladder.corners[4], [5., 7., 33.]);
        assert_eq!(ladder.corners[7], [9., 19., 33.]);
        assert_eq!(ladder.source_path_id, 123);
        assert!(ladder_volume(matrix, [0.; 3], [1., 0., 1.], 123, 20017, 25).is_err());
        assert!(ladder_volume(matrix, [f32::NAN; 3], [1.; 3], 123, 20017, 25).is_err());
    }
    #[test]
    fn tag_manager_contract_checks_mapping_truncation_and_budgets() {
        fn fixture(ladder_tag: bool, ladder_layer: bool) -> Vec<u8> {
            let mut out = vec![];
            for count in [29u32, 32] {
                out.extend_from_slice(&count.to_le_bytes());
                for index in 0..count {
                    let name = if (count == 29 && index == 17 && ladder_tag)
                        || (count == 32 && index == 25 && ladder_layer)
                    {
                        "Ladder".to_owned()
                    } else {
                        format!("Other_{index}")
                    };
                    out.extend_from_slice(&(name.len() as u32).to_le_bytes());
                    out.extend_from_slice(name.as_bytes());
                    while out.len() % 4 != 0 {
                        out.push(0);
                    }
                }
            }
            out
        }
        let good = fixture(true, true);
        assert!(verify_tag_manager_prefix(&good).is_ok());
        assert!(verify_tag_manager_prefix(&fixture(false, true)).is_err());
        assert!(verify_tag_manager_prefix(&fixture(true, false)).is_err());
        assert!(verify_tag_manager_prefix(&good[..good.len() - 1]).is_err());
        assert!(verify_tag_manager_prefix(&257u32.to_le_bytes()).is_err());
    }
    #[test]
    fn synthetic_bundle_spools_without_changing_original() {
        let payload = b"original bytes remain unchanged";
        let mut info = vec![0; 16];
        info.extend_from_slice(&1u32.to_be_bytes());
        info.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        info.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        info.extend_from_slice(&0u16.to_be_bytes());
        info.extend_from_slice(&1u32.to_be_bytes());
        info.extend_from_slice(&0u64.to_be_bytes());
        info.extend_from_slice(&(payload.len() as u64).to_be_bytes());
        info.extend_from_slice(&0u32.to_be_bytes());
        info.extend_from_slice(b"synthetic.resS\0");
        let mut bytes = b"UnityFS\0".to_vec();
        bytes.extend_from_slice(&6u32.to_be_bytes());
        bytes.extend_from_slice(b"5.x.x\0");
        bytes.extend_from_slice(b"2022.3.62f3\0");
        let size_offset = bytes.len();
        bytes.extend_from_slice(&0u64.to_be_bytes());
        bytes.extend_from_slice(&(info.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&(info.len() as u32).to_be_bytes());
        bytes.extend_from_slice(&0x40u32.to_be_bytes());
        bytes.extend_from_slice(&info);
        bytes.extend_from_slice(payload);
        let total = bytes.len() as u64;
        bytes[size_offset..size_offset + 8].copy_from_slice(&total.to_be_bytes());
        let root = tempfile::tempdir().unwrap();
        let scratch = root.path().join("scratch");
        fs::create_dir(&scratch).unwrap();
        let source = root.path().join("source.masterbundle");
        fs::write(&source, &bytes).unwrap();
        {
            let reader = BundleReader::open(&source, &scratch).unwrap();
            assert_eq!(reader.expanded_bytes, payload.len() as u64);
            let resource = reader.collection.resource("synthetic.resS").unwrap();
            let mut actual = vec![];
            resource.region.cursor().read_to_end(&mut actual).unwrap();
            assert_eq!(&actual, payload);
            assert_eq!(fs::read(&source).unwrap(), bytes);
            assert!(reader.container("missing", 1).is_err());
        }
        assert_eq!(fs::read_dir(scratch).unwrap().count(), 0);
        bytes.pop();
        fs::write(&source, bytes).unwrap();
        assert!(BundleReader::open(&source, root.path()).is_err());
    }
    #[test]
    fn streams_known_lzma_payload_and_refuses_truncation() {
        // Synthetic MIT test vector also used by unity-rs-core 0.6.3.
        let compressed = [
            0x5d, 0x00, 0x00, 0x10, 0x00, 0x00, 0x37, 0x18, 0x4a, 0xef, 0x3f, 0x62, 0x69, 0xc4,
            0xb6, 0xbd, 0x10, 0x76, 0x83, 0xb7, 0x38, 0xcc, 0xc7, 0xfb, 0xdb, 0x81, 0xd2, 0x24,
            0x01, 0xff, 0xff, 0xb1, 0xc8, 0x00, 0x00,
        ];
        let mut output = vec![];
        spool_lzma(&compressed[..], 19, &mut output).unwrap();
        assert_eq!(output, b"native-rust-payload");
        assert!(spool_lzma(&compressed[..20], 19, &mut Vec::new()).is_err());
    }
}
