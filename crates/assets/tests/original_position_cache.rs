#![cfg(feature = "import-bundles")]
//! Explicit live-pair exporter acceptance. Original numeric arrays stay on D/in RAM.
use native_assets::{
    bundle::character::CharacterIdentity,
    cache::character::{self, PositionOnlyCharacterCache},
    rig_source::{
        ObjectIdentity, from_audit::read_original_with_geometry, position_cache::from_live_pair,
        position_cache_io::write_original_position_cache,
    },
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

fn explicit(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).expect("Explicit local D path required"))
}
const OWNED_RUNTIME: &str = "D:/UnturnedRust/agents/agent-1";

/// Pure spelling/containment seam: inspect before Windows can erase dots or
/// spaces. Accept ordinary and canonical verbatim local drive prefixes equally.
fn windows_parts(path: &str) -> Result<Vec<String>, String> {
    let replaced = path.replace('/', "\\");
    let plain = replaced.strip_prefix("\\\\?\\").unwrap_or(&replaced);
    if !plain
        .get(..3)
        .is_some_and(|s| s.eq_ignore_ascii_case("d:\\"))
    {
        return Err("Select an absolute local D drive path".into());
    }
    let mut parts = vec!["d:".into()];
    if plain.len() == 3 {
        return Ok(parts);
    }
    for part in plain[3..].split('\\') {
        let stem = part
            .split('.')
            .next()
            .unwrap()
            .trim_end()
            .to_ascii_lowercase();
        if part.is_empty()
            || matches!(part, "." | "..")
            || part.ends_with(['.', ' '])
            || !part.is_ascii()
            || part.bytes().any(|b| b < 32 || b"<>:\"|?*".contains(&b))
            || matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
            || ["com", "lpt"].iter().any(|prefix| {
                stem.strip_prefix(prefix)
                    .is_some_and(|n| n.len() == 1 && matches!(n.as_bytes()[0], b'1'..=b'9'))
            })
        {
            return Err("Ambiguous path component/filename refused".into());
        }
        parts.push(part.to_ascii_lowercase());
    }
    Ok(parts)
}

fn mutable_policy(
    source: &str,
    owned: &str,
    scratch: &str,
    output: &str,
    receipt: &str,
    output_exists: bool,
    receipt_exists: bool,
) -> Result<(), String> {
    let source = windows_parts(source)?;
    let owned = windows_parts(owned)?;
    if owned != windows_parts(OWNED_RUNTIME)? {
        return Err("Unexpected canonical Agent1 runtime".into());
    }
    let scratch = windows_parts(scratch)?;
    let output = windows_parts(output)?;
    let receipt = windows_parts(receipt)?;
    for path in [&scratch, &output, &receipt] {
        if !path.starts_with(&owned) {
            return Err("Mutable test path must stay in the owned Agent1 runtime".into());
        }
        if path.starts_with(&source) {
            return Err("Mutable test path must be outside the source root".into());
        }
    }
    if output == receipt {
        return Err("Output and receipt must be distinct".into());
    }
    if output_exists || receipt_exists {
        return Err("Output and receipt must both be new files".into());
    }
    Ok(())
}

fn spelling(path: &Path) -> Result<&str, String> {
    path.to_str().ok_or_else(|| "Path must be UTF-8".into())
}

fn plain_existing(path: &Path, directory: bool) -> Result<PathBuf, String> {
    let requested = windows_parts(spelling(path)?)?;
    if !path.is_absolute() {
        return Err("Absolute path required".into());
    }
    for ancestor in path.ancestors() {
        let meta = fs::symlink_metadata(ancestor).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            return Err("Link path refused".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err("Reparse path refused".into());
            }
        }
        if (ancestor != path || directory) && !meta.is_dir()
            || (ancestor == path && !directory && !meta.is_file())
        {
            return Err("Expected a plain existing directory/file".into());
        }
    }
    let canonical = fs::canonicalize(path).map_err(|e| e.to_string())?;
    if windows_parts(spelling(&canonical)?)? != requested {
        return Err("Path normalization changed the selected components".into());
    }
    Ok(canonical)
}

fn new_file(path: &Path) -> Result<(PathBuf, bool), String> {
    windows_parts(spelling(path)?)?;
    let parent = plain_existing(path.parent().ok_or("Missing output parent")?, true)?;
    let path = parent.join(path.file_name().ok_or("Missing output filename")?);
    let exists = match fs::symlink_metadata(&path) {
        Ok(_) => true, // Any pre-existing file, directory or link is refused.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.to_string()),
    };
    Ok((path, exists))
}

struct TestPaths {
    root: PathBuf,
    scratch: PathBuf,
    output: PathBuf,
    receipt: PathBuf,
}
fn checked_test_paths(root: &Path, scratch: &Path, output: &Path, receipt: &Path) -> TestPaths {
    // Validate every original spelling before any canonicalization, source hash,
    // baseline read or import. Then repeat containment with canonical parents.
    mutable_policy(
        spelling(root).unwrap(),
        OWNED_RUNTIME,
        spelling(scratch).unwrap(),
        spelling(output).unwrap(),
        spelling(receipt).unwrap(),
        false,
        false,
    )
    .unwrap();
    let root = plain_existing(root, true).unwrap();
    let owned = plain_existing(Path::new(OWNED_RUNTIME), true).unwrap();
    let scratch = plain_existing(scratch, true).unwrap();
    let (output, output_exists) = new_file(output).unwrap();
    let (receipt, receipt_exists) = new_file(receipt).unwrap();
    mutable_policy(
        spelling(&root).unwrap(),
        spelling(&owned).unwrap(),
        spelling(&scratch).unwrap(),
        spelling(&output).unwrap(),
        spelling(&receipt).unwrap(),
        output_exists,
        receipt_exists,
    )
    .unwrap();
    TestPaths {
        root,
        scratch,
        output,
        receipt,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn identity_matches(source: &CharacterIdentity, rig: &ObjectIdentity) -> bool {
    source.serialized_file == rig.serialized_file
        && source.path_id == rig.path_id.to_string()
        && source.class_id == rig.class_id
        && source.object_bytes == rig.object_bytes
        && source.object_sha256 == hex(&rig.object_sha256)
}
fn bounded(path: &Path, cap: usize) -> Vec<u8> {
    let file = File::open(path).unwrap();
    let len = usize::try_from(file.metadata().unwrap().len()).unwrap();
    assert!(file.metadata().unwrap().is_file() && len <= cap);
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).unwrap();
    file.take(cap as u64 + 1).read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes.len(), len);
    bytes
}
fn source_hash(root: &Path, relative: &str) -> (u64, String) {
    let mut file = File::open(root.join(relative)).unwrap();
    let before = file.metadata().unwrap();
    assert!(before.is_file() && before.len() <= 128 * 1024 * 1024);
    let mut hash = Sha256::new();
    let mut bytes = 0u64;
    let mut buffer = [0; 65536];
    loop {
        let n = Read::by_ref(&mut file)
            .take(128 * 1024 * 1024 + 1 - bytes)
            .read(&mut buffer)
            .unwrap();
        if n == 0 {
            break;
        }
        bytes += n as u64;
        assert!(bytes <= 128 * 1024 * 1024);
        hash.update(&buffer[..n]);
    }
    let after = file.metadata().unwrap();
    assert_eq!(bytes, before.len());
    assert_eq!(after.len(), before.len());
    assert_eq!(after.modified().ok(), before.modified().ok());
    (bytes, format!("{:x}", hash.finalize()))
}
fn canonical(value: &impl serde::Serialize) -> Vec<u8> {
    let mut b = serde_json::to_vec_pretty(value).unwrap();
    b.push(b'\n');
    b
}
fn same(a: &[u8], b: &[u8], label: &str) {
    assert!(
        a == b,
        "{label}: length/SHA mismatch; numeric values withheld"
    );
}
struct HashWriter {
    hash: Sha256,
    bytes: usize,
}
impl Write for HashWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes = self.bytes.checked_add(bytes.len()).unwrap();
        assert!(self.bytes <= character::MAX_FILE_BYTES);
        self.hash.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn digest(cache: &PositionOnlyCharacterCache) -> (usize, String) {
    let mut w = HashWriter {
        hash: Sha256::new(),
        bytes: 0,
    };
    character::write_to(cache, &mut w).unwrap();
    (w.bytes, format!("{:x}", w.hash.finalize()))
}

#[test]
fn mutable_gate_accepts_canonical_windows_prefix_and_case() {
    let ordinary = "D:/UnturnedRust/agents/agent-1/outputs/cache.bin";
    let canonical = r"\\?\d:\UNTURNEDRUST\AGENTS\AGENT-1\outputs\cache.bin";
    assert_eq!(windows_parts(ordinary), windows_parts(canonical));
    assert!(
        mutable_policy(
            r"\\?\D:\SteamLibrary\steamapps\common\Unturned",
            OWNED_RUNTIME,
            "D:/UnturnedRust/agents/agent-1/temp",
            canonical,
            "D:/UnturnedRust/agents/agent-1/outputs/receipt.json",
            false,
            false,
        )
        .is_ok()
    );
}

#[test]
fn mutable_gate_refuses_every_inside_source_and_outside_owned_path() {
    let source = r"\\?\D:\UnturnedRust\agents\agent-1\source";
    let good = [
        "D:/UnturnedRust/agents/agent-1/temp",
        "D:/UnturnedRust/agents/agent-1/outputs/cache.bin",
        "D:/UnturnedRust/agents/agent-1/outputs/receipt.json",
    ];
    for bad in [
        "d:/unturnedrust/agents/agent-1/SOURCE/new-file",
        "D:/UnturnedRust/agents/agent-10/file",
        "D:/UnturnedRust/agents/agent-2/file",
        "D:/SteamLibrary/steamapps/common/Unturned/file",
        "D:/unowned/file",
    ] {
        for selected in 0..3 {
            let mut paths = good;
            paths[selected] = bad;
            assert!(
                mutable_policy(
                    source,
                    OWNED_RUNTIME,
                    paths[0],
                    paths[1],
                    paths[2],
                    false,
                    false
                )
                .is_err()
            );
        }
    }
}

#[test]
fn mutable_gate_refuses_original_normalization_and_filename_ambiguities() {
    for suffix in [
        "cache.bin:stream",
        "cache.bin.",
        "cache.bin ",
        "../outside/cache.bin",
        "./cache.bin",
        "parent/../cache.bin",
        "parent./cache.bin",
        "parent /cache.bin",
        "parent//cache.bin",
        "cache.bin/",
        "NUL.bin",
        "CON .json",
        "COM1",
        "name?",
        "name*",
        "name\n",
        "\u{00e9}.bin",
    ] {
        let bad = format!("{OWNED_RUNTIME}/outputs/{suffix}");
        assert!(windows_parts(&bad).is_err(), "Ambiguous spelling accepted");
    }
    for bad in [
        r"D:relative",
        r"\??\D:\file",
        r"\\server\share\file",
        "C:/file",
        "💥",
    ] {
        assert!(windows_parts(bad).is_err());
    }
}

#[test]
fn mutable_gate_refuses_preexisting_receipt_and_output_before_import() {
    let mut imports = 0;
    for (output_exists, receipt_exists) in [(true, false), (false, true), (true, true)] {
        let result = mutable_policy(
            "D:/SteamLibrary/steamapps/common/Unturned",
            OWNED_RUNTIME,
            "D:/UnturnedRust/agents/agent-1/temp",
            "D:/UnturnedRust/agents/agent-1/outputs/cache.bin",
            "D:/UnturnedRust/agents/agent-1/outputs/receipt.json",
            output_exists,
            receipt_exists,
        )
        .map(|()| {
            imports += 1;
        });
        assert!(result.is_err());
    }
    assert_eq!(imports, 0, "Preflight refusal must precede any import");
}

#[test]
fn mutable_gate_refuses_equal_output_receipt_with_canonical_case_alias() {
    assert!(
        mutable_policy(
            "D:/SteamLibrary/steamapps/common/Unturned",
            OWNED_RUNTIME,
            "D:/UnturnedRust/agents/agent-1/temp",
            "D:/UnturnedRust/agents/agent-1/outputs/cache.bin",
            r"\\?\d:\UNTURNEDRUST\AGENTS\AGENT-1\OUTPUTS\CACHE.BIN",
            false,
            false,
        )
        .is_err()
    );
}

#[test]
#[ignore = "Explicit original root/scratch/new output and accepted C010/C012 baselines on D"]
fn original_pair_exports_position_cache_without_source_or_bit_changes() {
    let TestPaths {
        root,
        scratch,
        output,
        receipt,
    } = checked_test_paths(
        &explicit("UNTURNED_ROOT"),
        &explicit("B2B2B_SCRATCH"),
        &explicit("B2B2B_OUTPUT"),
        &explicit("B2B2B_RECEIPT"),
    );
    let c010 = bounded(
        &plain_existing(&explicit("B2B2B_C010_BASELINE"), false).unwrap(),
        2 * 1024 * 1024,
    );
    let c012 = bounded(
        &plain_existing(&explicit("B2B2B_C012_BASELINE"), false).unwrap(),
        2 * 1024 * 1024,
    );
    let paths = [
        "Unturned_Data/resources.assets",
        "Unturned_Data/globalgamemanagers.assets",
        "Unturned_Data/globalgamemanagers",
        "Bundles/core.masterbundle",
    ];
    let before = paths.map(|p| source_hash(&root, p));
    let pair = read_original_with_geometry(&root, &scratch).unwrap();
    same(
        &canonical(pair.geometry().legacy().legacy()),
        &c010,
        "Accepted C010",
    );
    same(
        &canonical(&pair.geometry().report()),
        &c012,
        "Accepted C012",
    );
    let first = from_live_pair(&pair).unwrap();
    let data = first.data();
    let rig = pair.rig();
    let geometry = pair.geometry();
    assert_eq!(data.sources.len(), 4);
    assert_eq!(data.nodes.len(), rig.nodes().len());
    assert_eq!(data.skins.len(), rig.bindings().len());
    assert_eq!(data.skins.len(), geometry.meshes().len());
    assert_eq!(data.provenance.rig_content, *rig.content_generation());
    assert_eq!(data.provenance.graph, *rig.graph_generation());
    assert_eq!(
        hex(&data.provenance.geometry),
        geometry.payload_generation()
    );
    let legacy = geometry.legacy().legacy();
    let character_sources = &legacy.original.character.sources;
    let layout_source = &legacy.root_bones.layout.as_ref().unwrap().source;
    let mut declared: Vec<_> = character_sources.iter().collect();
    if let Some(previous) = declared.iter().find(|s| s.path == layout_source.path) {
        assert_eq!(previous.bytes, layout_source.bytes);
        assert_eq!(previous.sha256, layout_source.sha256);
    } else {
        declared.push(layout_source);
    }
    assert_eq!(declared.len(), paths.len());
    for (ordinal, source) in data.sources.iter().enumerate() {
        let live = declared[ordinal];
        let (bytes, hash) = &before[ordinal];
        assert_eq!(source.path, paths[ordinal]);
        assert_eq!(source.path, live.path);
        assert_eq!(source.bytes, live.bytes);
        assert_eq!(source.bytes, *bytes);
        assert_eq!(hex(&source.sha256), live.sha256);
        assert_eq!(hex(&source.sha256), *hash);
    }
    for (node, source) in data.nodes.iter().zip(rig.nodes()) {
        assert!(node.transform == source.transform && node.owner == source.owner);
        assert_eq!(
            node.parent,
            source.parent.map(|p| u32::try_from(p).unwrap())
        );
        assert!(
            node.translation_bits == source.translation.map(f32::to_bits)
                && node.rotation_bits == source.rotation_xyzw.map(f32::to_bits)
                && node.scale_bits == source.scale.map(f32::to_bits)
        );
    }
    for (skin, binding) in data.skins.iter().zip(rig.bindings()) {
        let candidates: Vec<_> = pair
            .geometry()
            .meshes()
            .iter()
            .filter(|m| {
                identity_matches(m.renderer(), &binding.renderer)
                    && identity_matches(m.mesh(), &binding.mesh)
            })
            .collect();
        assert_eq!(candidates.len(), 1);
        let mesh = candidates[0];
        assert!(skin.renderer == binding.renderer && skin.mesh == binding.mesh);
        assert_eq!(
            skin.renderer_node,
            u32::try_from(binding.renderer_node).unwrap()
        );
        assert_eq!(
            skin.root_bone_node,
            u32::try_from(binding.root_bone_node).unwrap()
        );
        assert!(
            skin.palette_nodes
                .iter()
                .map(|&n| n as usize)
                .eq(binding.palette_nodes.iter().copied())
        );
        assert!(
            skin.bind_rows_bits
                .iter()
                .copied()
                .eq(binding.bind_rows.iter().map(|r| r.map(f32::to_bits)))
        );
        assert!(
            skin.positions_bits.iter().copied().eq(mesh
                .attributes()
                .positions()
                .iter()
                .map(|p| p.map(f32::to_bits)))
        );
        assert_eq!(
            usize::from(skin.influence_dimension),
            mesh.influences().dimension()
        );
        assert!(
            skin.weight_bits == mesh.influences().weight_bits()
                && skin.palette_slots == mesh.influences().indices()
        );
        assert_eq!(
            u64::from(skin.source_index_count),
            mesh.preflight().raw.index_count
        );
        assert_eq!(skin.submeshes.len(), mesh.sub_meshes().len());
        let mut output_start = 0usize;
        for (ordinal, (submesh, source)) in skin.submeshes.iter().zip(mesh.sub_meshes()).enumerate()
        {
            let raw = source.source();
            assert_eq!(usize::try_from(submesh.ordinal).unwrap(), ordinal);
            assert_eq!(usize::try_from(submesh.ordinal).unwrap(), source.ordinal());
            assert_eq!(usize::try_from(submesh.output_start).unwrap(), output_start);
            assert_eq!(
                usize::try_from(submesh.output_count).unwrap(),
                source.indices().len()
            );
            assert_eq!(submesh.first_byte, raw.first_byte);
            assert_eq!(submesh.index_count, raw.index_count);
            assert_eq!(submesh.topology, raw.topology);
            assert_eq!(submesh.base_vertex, raw.base_vertex);
            assert_eq!(submesh.first_vertex, raw.first_vertex);
            assert_eq!(submesh.vertex_count, raw.vertex_count);
            let output_end = output_start.checked_add(source.indices().len()).unwrap();
            assert!(
                skin.triangle_indices[output_start..output_end] == *source.indices(),
                "Submesh index values differ; numeric values withheld"
            );
            output_start = output_end;
        }
        assert_eq!(output_start, skin.triangle_indices.len());
        assert!(
            skin.triangle_indices.iter().copied().eq(mesh
                .sub_meshes()
                .iter()
                .flat_map(|s| s.indices().iter().copied()))
        );
    }
    let first_digest = digest(&first);
    drop(pair);
    let second = write_original_position_cache(&root, &scratch, &output).unwrap();
    assert!(first.data() == second.data());
    assert_eq!(first.generation(), second.generation());
    assert_eq!(first_digest, digest(&second));
    let wire = bounded(&output, character::MAX_FILE_BYTES);
    let loaded = character::from_bytes(&wire, Some(*first.generation())).unwrap();
    assert!(loaded.data() == first.data());
    assert_eq!(
        first_digest,
        (wire.len(), format!("{:x}", Sha256::digest(&wire)))
    );
    let old_len = fs::read_dir(&scratch).unwrap().count();
    assert!(write_original_position_cache(&root, &scratch, &output).is_err());
    assert_eq!(old_len, fs::read_dir(&scratch).unwrap().count());
    same(
        &bounded(&output, character::MAX_FILE_BYTES),
        &wire,
        "Refused overwrite",
    );
    let after = paths.map(|p| source_hash(&root, p));
    assert_eq!(before, after);
    let source_manifest: Vec<_> = data
        .sources
        .iter()
        .map(|s| {
            serde_json::json!({
                "path":s.path,"bytes":s.bytes,"sha256":hex(&s.sha256),
            })
        })
        .collect();
    let record = serde_json::json!({"task":"CHAR-RIG001B2B2B","source_admission":"FreshSourceAdmitted during the two live imports only","cache_load":"CacheValidated + ExpectedKeyMatched; not persisted source authority","nodes":data.nodes.len(),"skins":data.skins.len(),"vertices":data.skins.iter().map(|s|s.positions_bits.len()).sum::<usize>(),"indices":data.skins.iter().map(|s|s.triangle_indices.len()).sum::<usize>(),"authored_pairs":data.skins.iter().map(|s|s.weight_bits.len()).sum::<usize>(),"sources":source_manifest,"source_unchanged":true,"cache_file_bytes":wire.len(),"cache_file_sha256":first_digest.1,"generation":hex(first.generation()),"generation_label":"Canonical UPOSCHR1 content generation; not persisted source authority","repeat_equal":true,"roundtrip_equal":true,"C010_unchanged":true,"C012_unchanged":true,"native_GPU_client_pose_appearance":"NOT RUN"});
    let mut bytes = serde_json::to_vec_pretty(&record).unwrap();
    bytes.push(b'\n');
    assert!(bytes.len() <= 16 * 1024);
    // Recheck the still-new receipt and its parents immediately before opening.
    let owned = plain_existing(Path::new(OWNED_RUNTIME), true).unwrap();
    let (receipt, receipt_exists) = new_file(&receipt).unwrap();
    mutable_policy(
        spelling(&root).unwrap(),
        spelling(&owned).unwrap(),
        spelling(&scratch).unwrap(),
        spelling(&output).unwrap(),
        spelling(&receipt).unwrap(),
        false,
        receipt_exists,
    )
    .unwrap();
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(receipt)
        .unwrap();
    file.write_all(&bytes).unwrap();
    file.sync_all().unwrap();
    println!(
        "B2B2B_METADATA={}B/SHA{:x}",
        bytes.len(),
        Sha256::digest(&bytes)
    );
}
