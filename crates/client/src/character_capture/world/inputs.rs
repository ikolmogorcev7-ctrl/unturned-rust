//! Select one complete set of inputs before allocating a world or Vulkan resources.
//! A descriptor contains keys only. No path or runtime option comes from JSON.
use crate::{
    Args,
    character_capture::surface::SurfaceFiles,
    character_cpu::{ClipFile, parse_generation, read_input},
};
use serde::{Deserialize, Deserializer, de::Error};
use std::path::{Path, PathBuf};

const MAX_DESCRIPTOR_BYTES: usize = 4096;

pub(super) struct Inputs {
    pub preview_sha256: Option<[u8; 32]>,
    pub positions: PathBuf,
    pub viewmodel: Option<(PathBuf, [u8; 32])>,
    pub generation: [u8; 32],
    pub root: u16,
    pub ordinal: usize,
    pub surface: Option<SurfaceFiles>,
    pub idle: Option<ClipFile>,
    pub walk: Option<ClipFile>,
    pub run: Option<ClipFile>,
    /// Full native-time set in GroundMotion::ALL order, exclusive with the above.
    pub ground: Option<Vec<ClipFile>>,
    pub catalog: Option<crate::animation_set::AnimationSet>,
    /// Wave and salute, followed by the left shoulder, right shoulder and skull roots.
    pub(super) gestures: Option<([ClipFile; 2], [u8; 3])>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptor {
    schema: u8,
    #[serde(deserialize_with = "digest")]
    generation: [u8; 32],
    root: u8,
    skin_ordinal: u8,
    #[serde(deserialize_with = "digest")]
    colour_sha256: [u8; 32],
    #[serde(deserialize_with = "digest")]
    image_sha256: [u8; 32],
    #[serde(default, deserialize_with = "optional_digest")]
    animation_set_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    viewmodel_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    idle_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    walk_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    run_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    crouch_idle_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    crouch_move_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    prone_idle_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    prone_move_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    climb_idle_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    climb_move_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    wave_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_digest")]
    salute_sha256: Option<[u8; 32]>,
    #[serde(default, deserialize_with = "optional_roots")]
    gesture_roots: Option<[u8; 3]>,
}

fn digest<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
    parse_generation(<&str>::deserialize(d)?).map_err(D::Error::custom)
}

// Omit the digest for an unused clip. Explicit null is invalid.
fn optional_digest<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[u8; 32]>, D::Error> {
    digest(d).map(Some)
}

// As with digests, only an absent field may yield None.
fn optional_roots<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[u8; 3]>, D::Error> {
    <[u8; 3]>::deserialize(d).map(Some)
}

impl Descriptor {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        // Serde also accepts positional arrays for structs. Require named keys.
        if bytes.trim_ascii_start().first() != Some(&b'{') {
            return Err("Expected a character preview JSON object".into());
        }
        let value: Self =
            serde_json::from_slice(bytes).map_err(|error| format!("Character preview: {error}"))?;
        if value.schema != 1 || value.skin_ordinal > 1 {
            return Err("Unsupported character preview schema or skin ordinal".into());
        }
        if value.animation_set_sha256.is_some()
            && (value.clip_keys().iter().any(Option::is_some)
                || value.wave_sha256.is_some()
                || value.salute_sha256.is_some()
                || value.gesture_roots.is_some()
                || value.climb_idle_sha256.is_some()
                || value.climb_move_sha256.is_some())
        {
            return Err("Cannot combine animation set and legacy clips".into());
        }
        if value.walk_sha256.is_some() && value.idle_sha256.is_none() {
            return Err("Character preview walk requires an idle clip".into());
        }
        if value.run_sha256.is_some() && value.walk_sha256.is_none() {
            return Err("Character preview run requires idle and walk clips".into());
        }
        let keys = value.clip_keys();
        if keys[3..].iter().any(Option::is_some) && keys.iter().any(Option::is_none) {
            return Err("Character preview crouch and prone require all seven ground clips".into());
        }
        match (value.climb_idle_sha256, value.climb_move_sha256) {
            (None, None) => {}
            (Some(_), Some(_)) if keys.iter().all(Option::is_some) => {}
            _ => return Err("Climb requires both ladder cycles and all ground cycles".into()),
        }
        match (value.wave_sha256, value.salute_sha256, value.gesture_roots) {
            (None, None, None) => {}
            (Some(_), Some(_), Some(roots)) => {
                if keys.iter().any(Option::is_none) {
                    return Err("Character gestures require all seven ground clips".into());
                }
                let [left, right, skull] = roots;
                if roots.contains(&value.root) || left == right || left == skull || right == skull {
                    return Err("Gesture roots must be distinct and exclude the player root".into());
                }
            }
            _ => {
                return Err(
                    "Character gestures require wave, salute and gesture roots together".into(),
                );
            }
        }
        Ok(value)
    }

    fn clip_keys(&self) -> [Option<[u8; 32]>; 7] {
        [
            self.idle_sha256,
            self.walk_sha256,
            self.run_sha256,
            self.crouch_idle_sha256,
            self.crouch_move_sha256,
            self.prone_idle_sha256,
            self.prone_move_sha256,
        ]
    }

    fn inputs(self, dir: &Path, hash: [u8; 32]) -> Inputs {
        let clip = |name, key| ClipFile {
            path: dir.join(name),
            sha256: Some(key),
        };
        let (idle, walk, run, ground) = match self.clip_keys() {
            [
                Some(idle),
                Some(walk),
                Some(run),
                Some(crouch_idle),
                Some(crouch_move),
                Some(prone_idle),
                Some(prone_move),
            ] => {
                let mut files = vec![
                    clip("idle.json", idle),
                    clip("walk.json", walk),
                    clip("run.json", run),
                    clip("crouch_idle.json", crouch_idle),
                    clip("crouch_move.json", crouch_move),
                    clip("prone_idle.json", prone_idle),
                    clip("prone_move.json", prone_move),
                ];
                if let (Some(idle), Some(moving)) = (self.climb_idle_sha256, self.climb_move_sha256)
                {
                    files.extend([
                        clip("climb_idle.json", idle),
                        clip("climb_move.json", moving),
                    ]);
                }
                (None, None, None, Some(files))
            }
            _ => (
                self.idle_sha256.map(|key| clip("idle.json", key)),
                self.walk_sha256.map(|key| clip("walk.json", key)),
                self.run_sha256.map(|key| clip("run.json", key)),
                None,
            ),
        };
        let gestures = self
            .wave_sha256
            .zip(self.salute_sha256)
            .zip(self.gesture_roots)
            .map(|((wave, salute), roots)| {
                (
                    [clip("wave.json", wave), clip("salute.json", salute)],
                    roots,
                )
            });
        Inputs {
            preview_sha256: Some(hash),
            viewmodel: self
                .viewmodel_sha256
                .map(|key| (dir.join("viewmodel.json"), key)),
            positions: dir.join("positions.bin"),
            generation: self.generation,
            root: self.root.into(),
            ordinal: self.skin_ordinal.into(),
            surface: Some(SurfaceFiles {
                uv: dir.join("mesh.uv"),
                colour: dir.join("colour.rgba"),
                file_key: self.colour_sha256,
                image_key: self.image_sha256,
            }),
            idle,
            walk,
            run,
            ground,
            catalog: None,
            gestures,
        }
    }
}

impl Inputs {
    pub(super) fn resolve(args: &Args) -> Result<Self, String> {
        if let Some(path) = &args.character_preview {
            let hash = args
                .character_preview_sha256
                .ok_or("Missing preview SHA-256")?;
            let dir = path.parent().ok_or("Missing preview directory")?;
            let bytes = read_input(path, "preview", MAX_DESCRIPTOR_BYTES, Some(hash))?;
            let descriptor = Descriptor::parse(&bytes)?;
            let catalog_hash = descriptor.animation_set_sha256;
            let mut inputs = descriptor.inputs(dir, hash);
            if let Some(key) = catalog_hash {
                if args.character_step_sync {
                    return Err(
                        "Animation set uses native timing and rejects --character-step-sync".into(),
                    );
                }
                inputs.catalog = Some(crate::animation_set::AnimationSet::load(dir, key)?);
            }
            if inputs.ground.is_some() && args.character_step_sync {
                return Err(
                    "Seven ground clips use native timing and reject --character-step-sync".into(),
                );
            }
            if inputs.run.is_some() && !args.character_step_sync {
                return Err("Character preview run requires --character-step-sync".into());
            }
            return Ok(inputs);
        }
        let surface = if let Some(uv) = &args.character_uv {
            Some(SurfaceFiles {
                uv: uv.clone(),
                colour: args
                    .character_colour
                    .clone()
                    .ok_or("World UV requires --character-colour")?,
                file_key: args
                    .character_colour_sha256
                    .ok_or("Missing colour SHA-256")?,
                image_key: args
                    .character_image_sha256
                    .ok_or("Missing selected image SHA-256")?,
            })
        } else {
            None
        };
        let clip = |path| ClipFile { path, sha256: None };
        Ok(Self {
            preview_sha256: None,
            viewmodel: None,
            positions: args
                .character_world_cache
                .clone()
                .ok_or("Missing position cache")?,
            generation: args
                .character_expected_generation
                .ok_or("Missing generation")?,
            root: args.character_world_root.ok_or("Missing world root")?,
            ordinal: args.character_skin_ordinal.ok_or("Missing skin ordinal")?,
            surface,
            idle: args.character_pose_clip.clone().map(clip),
            walk: args.character_walk_clip.clone().map(clip),
            run: None,
            ground: None,
            catalog: None,
            gestures: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use serde_json::json;

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn descriptor() -> serde_json::Value {
        json!({
            "schema": 1, "generation": KEY, "skin_ordinal": 1, "root": 19,
            "colour_sha256": "1".repeat(64), "image_sha256": "2".repeat(64)
        })
    }

    #[test]
    fn viewmodel_requires_a_digest_and_has_no_custom_path() {
        let mut v = descriptor();
        let parse = |v: &serde_json::Value| Descriptor::parse(&serde_json::to_vec(v).unwrap());
        for value in [serde_json::Value::Null, json!(""), json!("../another.json")] {
            v["viewmodel_sha256"] = value;
            assert!(parse(&v).is_err());
        }
        v["viewmodel_sha256"] = json!("a1".repeat(32));
        let input = parse(&v).unwrap().inputs(Path::new("model"), [1; 32]);
        assert_eq!(
            input.viewmodel,
            Some((Path::new("model").join("viewmodel.json"), [0xa1; 32]))
        );
    }

    #[test]
    fn only_named_bounded_selections_are_accepted() {
        let parse = |s: &str| Descriptor::parse(s.as_bytes()).is_ok();
        for (field, value) in [
            ("schema", json!(2)),
            ("root", json!(256)),
            ("skin_ordinal", json!(2)),
            ("generation", json!(KEY.to_ascii_uppercase())),
            ("colour_sha256", json!("01")),
            ("image_sha256", json!(null)),
            ("idle_sha256", json!(null)),
            ("walk_sha256", json!(KEY)),
            ("run_sha256", json!(KEY)),
            ("positions", json!("../other.bin")),
        ] {
            let mut input = descriptor();
            input[field] = value;
            assert!(!parse(&input.to_string()), "{field}");
        }
        let record = descriptor().to_string();
        assert!(!parse(&record.replacen('{', "{\"root\":4,", 1)));
        assert!(!parse(&format!("{record} {{}}")));
        assert!(!parse(
            &json!([1, KEY, 0, 0, KEY, KEY, KEY, KEY]).to_string()
        ));
        let mut missing = descriptor();
        missing.as_object_mut().unwrap().remove("image_sha256");
        assert!(!parse(&missing.to_string()));
    }

    #[test]
    fn descriptor_uses_only_declared_motion_and_fixed_siblings() {
        let dir = Path::new("one directory");
        let mut input = descriptor();
        let keys = ["idle_sha256", "walk_sha256", "run_sha256"];
        for count in 0..=keys.len() {
            if count > 0 {
                input[keys[count - 1]] = json!(KEY);
            }
            let bytes = serde_json::to_vec(&input).unwrap();
            let files = Descriptor::parse(&bytes).unwrap().inputs(dir, [3; 32]);
            assert!(files.ground.is_none());
            assert!(files.gestures.is_none());
            assert_eq!((files.root, files.ordinal), (19, 1));
            assert_eq!(files.positions, dir.join("positions.bin"));
            let surface = files.surface.unwrap();
            assert_eq!(surface.uv, dir.join("mesh.uv"));
            assert_eq!(surface.colour, dir.join("colour.rgba"));
            assert_eq!(surface.file_key, [0x11; 32]);
            assert_eq!(surface.image_key, [0x22; 32]);
            for (file, present, name) in [
                (files.idle, count >= 1, "idle.json"),
                (files.walk, count >= 2, "walk.json"),
                (files.run, count == 3, "run.json"),
            ] {
                assert_eq!(file.is_some(), present);
                if let Some(file) = file {
                    assert_eq!(file.path, dir.join(name));
                    assert_eq!(file.sha256, Some(parse_generation(KEY).unwrap()));
                }
            }
        }
    }

    #[test]
    fn run_requires_both_companions_and_a_valid_digest() {
        let mut input = descriptor();
        input["run_sha256"] = json!(KEY);
        input["idle_sha256"] = json!(KEY);
        input["walk_sha256"] = json!(KEY);
        for missing in ["idle_sha256", "walk_sha256"] {
            let mut partial = input.clone();
            partial.as_object_mut().unwrap().remove(missing);
            assert!(Descriptor::parse(&serde_json::to_vec(&partial).unwrap()).is_err());
        }
        for invalid in [json!(null), json!("ff"), json!(KEY.to_ascii_uppercase())] {
            input["run_sha256"] = invalid;
            assert!(Descriptor::parse(&serde_json::to_vec(&input).unwrap()).is_err());
        }
    }

    fn live_args(dir: &Path, input: &serde_json::Value) -> Args {
        let path = dir.join("preview.json");
        let bytes = serde_json::to_vec(input).unwrap();
        let hash = native_assets::source::sha256(&bytes);
        std::fs::write(&path, bytes).unwrap();
        Args::try_parse_from([
            "native-client",
            "--character-live",
            "--character-preview",
            path.to_str().unwrap(),
            "--character-preview-sha256",
            &hash,
            "--character-observer",
            "1,2,3,0,1,0",
        ])
        .unwrap()
    }

    #[test]
    fn run_selection_requires_step_sync_and_pins_the_run_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut input = descriptor();
        input["idle_sha256"] = json!(KEY);
        input["walk_sha256"] = json!("3".repeat(64));
        input["run_sha256"] = json!("4".repeat(64));
        let mut args = live_args(dir.path(), &input);
        assert!(
            Inputs::resolve(&args)
                .err()
                .unwrap()
                .contains("--character-step-sync")
        );
        args.character_step_sync = true;
        let inputs = Inputs::resolve(&args).unwrap();
        assert_eq!(inputs.walk.unwrap().sha256, Some([0x33; 32]));
        let run = inputs.run.unwrap();
        assert_eq!(run.path, dir.path().join("run.json"));
        assert_eq!(run.sha256, Some([0x44; 32]));
    }

    const GROUND_NAMES: [&str; 7] = [
        "idle",
        "walk",
        "run",
        "crouch_idle",
        "crouch_move",
        "prone_idle",
        "prone_move",
    ];

    fn with_clips(mask: u8) -> serde_json::Value {
        let mut input = descriptor();
        for (i, name) in GROUND_NAMES.iter().enumerate() {
            if mask & (1 << i) != 0 {
                input[format!("{name}_sha256")] = json!(format!("{:02x}", i + 1).repeat(32));
            }
        }
        input
    }

    #[test]
    fn only_legacy_prefixes_or_the_complete_ground_set_are_valid() {
        for mask in 0..=127 {
            let bytes = serde_json::to_vec(&with_clips(mask)).unwrap();
            assert_eq!(
                Descriptor::parse(&bytes).is_ok(),
                matches!(mask, 0 | 1 | 3 | 7 | 127),
                "clip selection {mask:07b}"
            );
        }
        for name in &GROUND_NAMES[3..] {
            for invalid in [json!(null), json!("ff"), json!(KEY.to_ascii_uppercase())] {
                let mut input = with_clips(127);
                input[format!("{name}_sha256")] = invalid;
                assert!(Descriptor::parse(&serde_json::to_vec(&input).unwrap()).is_err());
            }
        }
    }

    #[test]
    fn seven_clips_pin_all_siblings_in_motion_order_and_use_native_timing() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = live_args(dir.path(), &with_clips(127));
        let files = Inputs::resolve(&args).unwrap();
        assert!(files.idle.is_none() && files.walk.is_none() && files.run.is_none());
        assert!(files.gestures.is_none());
        for (i, (file, name)) in files
            .ground
            .unwrap()
            .into_iter()
            .zip(GROUND_NAMES)
            .enumerate()
        {
            assert_eq!(file.path, dir.path().join(format!("{name}.json")));
            assert_eq!(file.sha256, Some([i as u8 + 1; 32]));
        }
        args.character_step_sync = true;
        assert!(
            Inputs::resolve(&args)
                .err()
                .unwrap()
                .contains("--character-step-sync")
        );
    }

    #[test]
    fn catalog_is_pinned_and_exclusive_with_legacy_files() {
        let mut d = descriptor();
        d["animation_set_sha256"] = json!("ab".repeat(32));
        let dir = tempfile::tempdir().unwrap();
        let args = live_args(dir.path(), &d);
        assert!(Inputs::resolve(&args).is_err());
        std::fs::write(dir.path().join("animations.json"), b"{}").unwrap();
        assert!(
            Inputs::resolve(&args)
                .err()
                .unwrap()
                .contains("SHA-256 mismatch")
        );
        for mut mixed in [with_clips(1), with_clips(127), with_gestures()] {
            mixed["animation_set_sha256"] = d["animation_set_sha256"].clone();
            assert!(Descriptor::parse(&serde_json::to_vec(&mixed).unwrap()).is_err());
        }
        d["animation_set_sha256"] = json!(null);
        assert!(Descriptor::parse(&serde_json::to_vec(&d).unwrap()).is_err());
    }

    #[test]
    fn ladder_is_an_atomic_extension_of_the_full_set() {
        let dir = tempfile::tempdir().unwrap();
        for mask in 0..=127 {
            let mut value = with_clips(mask);
            for (name, key) in [("climb_idle_sha256", "a1"), ("climb_move_sha256", "b2")] {
                value[name] = json!(key.repeat(32));
                assert_eq!(
                    Descriptor::parse(&serde_json::to_vec(&value).unwrap()).is_ok(),
                    mask == 127 && name == "climb_move_sha256"
                );
            }
        }
        let mut d = with_gestures();
        d["climb_move_sha256"] = json!("b2".repeat(32));
        assert!(Descriptor::parse(&serde_json::to_vec(&d).unwrap()).is_err());
        d["climb_idle_sha256"] = json!("a1".repeat(32));
        let files = Inputs::resolve(&live_args(dir.path(), &d)).unwrap();
        assert!(files.gestures.is_some());
        let clips = files.ground.unwrap();
        assert_eq!(clips.len(), 9);
        for (i, key, name) in [(7, 0xa1, "climb_idle.json"), (8, 0xb2, "climb_move.json")] {
            assert_eq!(clips[i].path, dir.path().join(name));
            assert_eq!(clips[i].sha256, Some([key; 32]));
        }
        for field in ["climb_idle_sha256", "climb_move_sha256"] {
            for bad in [json!(null), json!("01"), json!("AB".repeat(32))] {
                let mut broken = d.clone();
                broken[field] = bad;
                assert!(Descriptor::parse(&serde_json::to_vec(&broken).unwrap()).is_err());
            }
        }
    }

    fn with_gestures() -> serde_json::Value {
        let mut input = with_clips(127);
        input["wave_sha256"] = json!("ab".repeat(32));
        input["salute_sha256"] = json!("cd".repeat(32));
        input["gesture_roots"] = json!([255, 0, 7]);
        input
    }

    #[test]
    fn gesture_files_and_branches_have_fixed_order() {
        let dir = tempfile::tempdir().unwrap();
        let args = live_args(dir.path(), &with_gestures());
        let files = Inputs::resolve(&args).unwrap();
        assert!(files.ground.is_some());
        let ([wave, salute], roots) = files.gestures.unwrap();
        assert_eq!(roots, [255, 0, 7]);
        assert_eq!(wave.path, dir.path().join("wave.json"));
        assert_eq!(wave.sha256, Some([0xab; 32]));
        assert_eq!(salute.path, dir.path().join("salute.json"));
        assert_eq!(salute.sha256, Some([0xcd; 32]));
    }

    #[test]
    fn gesture_fields_are_a_complete_extension_of_the_seven_ground_clips() {
        let valid =
            |v: &serde_json::Value| Descriptor::parse(&serde_json::to_vec(v).unwrap()).is_ok();
        let fields = ["wave_sha256", "salute_sha256", "gesture_roots"];
        for mask in 1..7 {
            let mut input = with_gestures();
            for (i, field) in fields.iter().enumerate() {
                if mask & (1 << i) == 0 {
                    input.as_object_mut().unwrap().remove(*field);
                }
            }
            assert!(!valid(&input), "partial gestures {mask:03b}");
        }
        for field in fields {
            let mut input = with_clips(127);
            input[field] = json!(null);
            assert!(!valid(&input), "{field}");
        }
        for mask in [0, 1, 3, 7] {
            let mut input = with_clips(mask);
            let all = with_gestures();
            for field in fields {
                input[field] = all[field].clone();
            }
            assert!(!valid(&input), "incomplete ground set {mask}");
        }
    }

    #[test]
    fn malformed_gesture_keys_and_invalid_branches_are_rejected() {
        for (field, value) in [
            ("wave_sha256", json!(KEY.to_ascii_uppercase())),
            ("salute_sha256", json!("ab")),
            ("gesture_roots", json!([1, 2])),
            ("gesture_roots", json!([1, 2, 3, 4])),
            ("gesture_roots", json!([1, 2, 256])),
            ("gesture_roots", json!([19, 2, 3])),
            ("gesture_roots", json!([1, 1, 3])),
            ("gesture_roots", json!([1, 2, 1])),
            ("gesture_roots", json!([1, 2, 2])),
            ("wave_path", json!("../wave.json")),
        ] {
            let mut input = with_gestures();
            input[field] = value;
            assert!(
                Descriptor::parse(&serde_json::to_vec(&input).unwrap()).is_err(),
                "{input}"
            );
        }
    }

    #[test]
    fn live_view_is_exclusive_with_readback_and_has_an_optional_limit() {
        let options = [
            "native-client",
            "--character-live",
            "--character-preview",
            "preview.json",
            "--character-preview-sha256",
            KEY,
            "--character-observer",
            "1,2,3,0,1,0",
        ];
        let parse = |extra: &[&str]| Args::try_parse_from(options.iter().chain(extra));
        let audio = [
            "--character-step-sync",
            "--scene",
            "scene.bin",
            "--audio-bank",
            "bank",
            "--audio-surface",
            "Tile",
        ];
        assert!(parse(&audio).is_ok());
        assert!(Args::try_parse_from(["native-client", "--character-step-sync"]).is_err());
        assert!(
            Args::try_parse_from(["native-client", "--character-step-sync", "--headless"]).is_err()
        );
        let png = options
            .iter()
            .copied()
            .filter(|x| *x != "--character-live")
            .chain(["--frames", "1", "--character-png", "a.png"])
            .chain(audio);
        assert!(Args::try_parse_from(png).is_err());
        assert!(parse(&["--character-light=2,3,-4,0.3"]).is_ok());
        for invalid in ["1,1,1", "1,1,1,0,1", "NaN,1,1,0", "0,0,0,0.5", "1,0,0,2"] {
            assert!(parse(&["--character-light", invalid]).is_err());
        }
        assert!(Args::try_parse_from(["native-client", "--character-light=2,3,4,0.3"]).is_err());
        let live = parse(&[]).unwrap();
        assert!(live.character_light.is_none());
        assert!(live.character_live && live.character_png.is_none() && live.frames.is_none());
        let limited = parse(&["--frames", "3", "--width", "3440", "--height", "1440"]).unwrap();
        assert_eq!(
            (limited.frames, limited.width, limited.height),
            (Some(3), 3440, 1440)
        );
        for forbidden in [
            &["--character-png", "test.png"][..],
            &["--capture", "test.png"],
            &["--headless"],
            &["--report", "report.json"],
            &["--character-world-root", "0"],
            &["--character-world-cache", "positions.bin"],
            &["--character-cpu-cache", "positions.bin"],
        ] {
            assert!(parse(forbidden).is_err(), "{forbidden:?}");
        }
        for skip in [2, 4, 6] {
            let mut partial = options.to_vec();
            partial.drain(skip..skip + 2);
            assert!(Args::try_parse_from(partial).is_err());
        }
        assert!(Args::try_parse_from(["native-client", "--character-live"]).is_err());
        assert!(Args::try_parse_from(["native-client", "--character-live", "--headless"]).is_err());
        let ordinary = Args::try_parse_from(["native-client", "--frames", "12"]).unwrap();
        assert!(!ordinary.character_live && ordinary.character_preview.is_none());
    }

    #[test]
    fn descriptor_budget_and_preview_defaults_are_checked_before_companions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preview.json");
        let mut bytes = serde_json::to_vec(&descriptor()).unwrap();
        bytes.resize(MAX_DESCRIPTOR_BYTES, b' ');
        let hash = native_assets::source::sha256(&bytes);
        let args = Args::try_parse_from([
            "native-client",
            "--character-preview",
            path.to_str().unwrap(),
            "--character-preview-sha256",
            &hash,
            "--frames",
            "1",
            "--character-observer",
            "1,2,3,0,1,0",
            "--character-png",
            "test.png",
        ])
        .unwrap();
        assert_eq!((args.width, args.height), (512, 384));
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(Inputs::resolve(&args).unwrap().ordinal, 1);
        bytes.push(b' ');
        std::fs::write(&path, bytes).unwrap();
        assert!(Inputs::resolve(&args).err().unwrap().contains("length"));
    }
}
