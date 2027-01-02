//! Bounded, read-only Tutorial map input. Source bytes are fingerprinted when
//! parsed, so the provenance table refers to precisely the data being imported.
use crate::{
    cache::SourceFile,
    tutorial::{
        self, HeightmapTile, MapError, ObjectPlacements, PlayerSpawn, SplatmapTile, TerrainPatch,
        TileDefinition,
    },
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub struct TutorialInputs {
    pub terrain: TerrainPatch,
    pub spawns: Vec<PlayerSpawn>,
    pub placements: ObjectPlacements,
    pub tiles: Vec<TileDefinition>,
    pub splatmaps: Vec<SplatmapTile>,
    pub sources: Vec<SourceFile>,
}

/// `map_root` is the selected installation's Maps/Tutorial directory.
/// Returns a 256 m square around the original spawn in SDK coordinates.
/// Holes are rejected until both rendering and collision support them.
pub fn load_tutorial(map_root: &Path) -> Result<TutorialInputs, MapError> {
    let metadata = fs::symlink_metadata(map_root).map_err(io_error)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(MapError(
            "Tutorial root must be a regular directory, not a link".into(),
        ));
    }
    let root = fs::canonicalize(map_root).map_err(io_error)?;
    let mut sources = Vec::new();
    let hierarchy = read_source(&root, "Level.hierarchy", &mut sources)?;
    let text = std::str::from_utf8(&hierarchy)
        .map_err(|_| MapError("Level.hierarchy is not UTF-8".into()))?;
    let tiles = tutorial::parse_landscape_hierarchy(text)?;
    let spawn_bytes = read_source(&root, "Spawns/Players.dat", &mut sources)?;
    let spawns = tutorial::parse_player_spawns(&spawn_bytes)?;
    let object_bytes = read_source(&root, "Level/Objects.dat", &mut sources)?;
    let placements = tutorial::parse_objects(&object_bytes)?;
    let mut heightmaps = Vec::new();
    let mut splatmaps = Vec::new();
    for coord in [[-1, -1], [-1, 0], [0, -1], [0, 0]] {
        if !tiles.iter().any(|tile| tile.coord == coord) {
            return Err(MapError(format!(
                "Tutorial hierarchy is missing tile {},{}",
                coord[0], coord[1]
            )));
        }
        let holes = format!("Landscape/Holes/Tile_{}_{}.bin", coord[0], coord[1]);
        // Even a small hole is material to walking/collision. Never fill it silently.
        if root.join(&holes).try_exists().map_err(io_error)? {
            return Err(MapError(format!(
                "terrain holes are not yet supported: {holes}"
            )));
        }
        let height_path = format!(
            "Landscape/Heightmaps/Tile_{}_{}_Source.heightmap",
            coord[0], coord[1]
        );
        let bytes = read_source(&root, &height_path, &mut sources)?;
        heightmaps.push(HeightmapTile::parse(coord, &bytes)?);
        let splat_path = format!(
            "Landscape/Splatmaps/Tile_{}_{}_Source.splatmap",
            coord[0], coord[1]
        );
        let bytes = read_source(&root, &splat_path, &mut sources)?;
        splatmaps.push(SplatmapTile::parse(coord, &bytes)?);
    }
    let terrain = tutorial::extract_patch(&heightmaps, [-24, -24], [40, 40])?;
    Ok(TutorialInputs {
        terrain,
        spawns,
        placements,
        tiles,
        splatmaps,
        sources,
    })
}

fn io_error(error: std::io::Error) -> MapError {
    MapError(error.to_string())
}

fn checked_source(root: &Path, relative: &str) -> Result<PathBuf, MapError> {
    let mut path = root.to_path_buf();
    for component in relative.split('/') {
        if component.is_empty()
            || component == "."
            || component == ".."
            || component.contains(['\\', ':'])
        {
            return Err(MapError("invalid map-relative input path".into()));
        }
        path.push(component);
        let metadata = fs::symlink_metadata(&path).map_err(io_error)?;
        if is_link(&metadata) {
            return Err(MapError(format!("map input is a link: {relative}")));
        }
    }
    let canonical = fs::canonicalize(path).map_err(io_error)?;
    if !canonical.starts_with(root) {
        return Err(MapError("map input escapes selected root".into()));
    }
    Ok(canonical)
}

fn read_source(
    root: &Path,
    relative: &str,
    sources: &mut Vec<SourceFile>,
) -> Result<Vec<u8>, MapError> {
    let bytes = read_regular_file(root, relative, 16 * 1024 * 1024)?;
    sources.push(SourceFile {
        path: format!("Maps/Tutorial/{relative}"),
        sha256: format!("{:x}", Sha256::digest(&bytes)),
        bytes: bytes.len() as u64,
    });
    Ok(bytes)
}

pub(crate) fn read_regular_file(
    root: &Path,
    relative: &str,
    limit: u64,
) -> Result<Vec<u8>, MapError> {
    let path = checked_source(root, relative)?;
    let file = fs::File::open(&path).map_err(io_error)?;
    let before = file.metadata().map_err(io_error)?;
    if !before.is_file() || before.len() > limit {
        return Err(MapError(format!(
            "input exceeds regular-file/{limit} byte limit: {relative}"
        )));
    }
    let mut bytes = Vec::with_capacity(before.len() as usize);
    (&file)
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    let after = file.metadata().map_err(io_error)?;
    if bytes.len() as u64 > limit
        || bytes.len() as u64 != before.len()
        || after.len() != before.len()
        || before.modified().ok() != after.modified().ok()
    {
        return Err(MapError(format!(
            "map input changed while reading: {relative}"
        )));
    }
    Ok(bytes)
}

pub(crate) fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tutorial_inputs_reproduce_a_complete_synthetic_map_and_reject_holes() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        for folder in [
            "Spawns",
            "Level",
            "Landscape/Heightmaps",
            "Landscape/Splatmaps",
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let mut hierarchy = String::from(
            "Items\n[\n{\nType \"SDG.Framework.Landscapes.Landscape, Assembly-CSharp\"\nItem\n{\nTiles\n[\n",
        );
        for coord in [[-1, -1], [-1, 0], [0, -1], [0, 0]] {
            hierarchy.push_str(&format!("{{\nCoord\n{{\nX {}\nY {}\n}}\nMaterials\n[\n{{\nGUID 0123456789abcdef1032547698badcfe\n}}\n]\n}}\n",coord[0],coord[1]));
            fs::write(
                root.join(format!(
                    "Landscape/Heightmaps/Tile_{}_{}_Source.heightmap",
                    coord[0], coord[1]
                )),
                32_000_u16.to_be_bytes().repeat(257 * 257),
            )
            .unwrap();
            fs::write(
                root.join(format!(
                    "Landscape/Splatmaps/Tile_{}_{}_Source.splatmap",
                    coord[0], coord[1]
                )),
                [255, 0, 0, 0, 0, 0, 0, 0].repeat(256 * 256),
            )
            .unwrap();
        }
        hierarchy.push_str("]\n}\n}\n]\n");
        fs::write(root.join("Level.hierarchy"), &hierarchy).unwrap();
        let mut spawn = vec![4, 1];
        for value in [1.0_f32, 2.0, 3.0] {
            spawn.extend_from_slice(&value.to_le_bytes());
        }
        spawn.extend_from_slice(&[80, 0]);
        fs::write(root.join("Spawns/Players.dat"), &spawn).unwrap();
        let mut objects = vec![12];
        objects.extend_from_slice(&1_u32.to_le_bytes());
        objects.extend_from_slice(&[0; 8192]);
        fs::write(root.join("Level/Objects.dat"), objects).unwrap();
        let inputs = load_tutorial(root).unwrap();
        assert_eq!(inputs.sources.len(), 11);
        assert_eq!(inputs.terrain.origin, [-96.0, -96.0]);
        assert_eq!(inputs.terrain.dimensions, [65, 65]);
        assert_eq!(inputs.spawns[0].point, [1.0, 2.0, 3.0]);
        assert_eq!(inputs.splatmaps.len(), 4);
        assert!(inputs.placements.objects.is_empty());
        assert_eq!(fs::read(root.join("Spawns/Players.dat")).unwrap(), spawn);
        fs::create_dir_all(root.join("Landscape/Holes")).unwrap();
        fs::write(root.join("Landscape/Holes/Tile_0_0.bin"), [1]).unwrap();
        assert!(load_tutorial(root).err().unwrap().0.contains("holes"));
    }

    #[test]
    fn checked_input_refuses_paths_outside_root() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("known.dat"), b"content").unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        for path in [
            "../known.dat",
            "a/../known.dat",
            "D:/known.dat",
            "a\\known.dat",
            "/known.dat",
        ] {
            assert!(checked_source(&root, path).is_err());
        }
        let mut sources = Vec::new();
        let bytes = read_source(&root, "known.dat", &mut sources).unwrap();
        assert_eq!(bytes, b"content");
        assert_eq!(sources[0].bytes, 7);
        assert_eq!(sources[0].path, "Maps/Tutorial/known.dat");
        assert_eq!(
            sources[0].sha256,
            format!("{:x}", Sha256::digest(b"content"))
        );
        assert_eq!(fs::read(root.join("known.dat")).unwrap(), b"content");
    }

    #[cfg(unix)]
    #[test]
    fn linked_input_is_rejected_even_inside_the_map_root() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("target.dat"), b"x").unwrap();
        std::os::unix::fs::symlink("target.dat", dir.path().join("linked.dat")).unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        assert!(checked_source(&root, "linked.dat").is_err());
    }
}
