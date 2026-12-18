#[path = "../src/character_cpu/bridge/fixtures.rs"]
mod fixtures;

use native_assets::cache::character::{CacheInput, PositionOnlyCharacterCache, write_to};
use serde_json::{Value, json};
use std::{
    fmt::Write as _,
    fs::{self, File},
    path::Path,
    process::{Command, Output},
};

const CACHE: &str = "--character-cpu-cache";
const FRAMES: &str = "--character-frame-nodes";
const KEY: &str = "--character-expected-generation";
const FILE: &str = "character cache.bin";

fn client(directory: &Path) -> Command {
    let driver = directory.join("absent-vulkan-driver.json");
    let mut command = Command::new(env!("CARGO_BIN_EXE_native-client"));
    command
        .current_dir(directory)
        .env("UNTURNED_AGENT_OUTPUTS", directory)
        .env("VK_DRIVER_FILES", &driver)
        .env("VK_ICD_FILENAMES", &driver);
    command
}

fn write_cache(directory: &Path, input: CacheInput) -> String {
    let cache = PositionOnlyCharacterCache::try_new(input).unwrap();
    write_to(&cache, File::create(directory.join(FILE)).unwrap()).unwrap();
    let mut key = String::new();
    for byte in cache.generation() {
        write!(&mut key, "{byte:02x}").unwrap();
    }
    key
}

fn failure(output: Output, code: i32) -> String {
    let error = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "{error}");
    assert!(
        output.stdout.is_empty(),
        "unexpected stdout: {:?}",
        output.stdout
    );
    assert!(!error.is_empty());
    error.into_owned()
}

#[test]
fn both_skins_publish_one_bounded_cpu_report_with_optional_expected_generation() {
    let dir = tempfile::tempdir().unwrap();
    let key = write_cache(dir.path(), fixtures::fixture());
    for check_key in [false, true] {
        let mut command = client(dir.path());
        command.args([CACHE, FILE, FRAMES, "2,2"]);
        if check_key {
            command.args([KEY, &key]);
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.len() <= 8192);
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["schema"], 1);
        assert_eq!(report["mode"], "character_cpu");
        assert_eq!(report["cache_generation"], key);
        assert_eq!(report["evidence"]["cache_validated"], true);
        assert_eq!(report["evidence"]["expected_key_matched"], check_key);
        assert_eq!(report["frame_policy"], "CallerSelectedDiagnosticNodeFrame");
        assert_eq!(report["pose_policy"], "SerializedDefaultsBeforeRuntime");
        assert_eq!(report["local_instance_revision"], 1);
        assert_eq!(report["node_count"], 4);
        assert_eq!(report["skin_count"], 2);
        let skins = report["skins"].as_array().unwrap();
        assert_eq!(skins.len(), 2);
        for (i, skin) in skins.iter().enumerate() {
            assert_eq!(skin["ordinal"], i);
            assert_eq!(skin["vertices"], 3);
            assert_eq!(skin["output_positions"], 3);
            assert_eq!(skin["triangle_indices"], 6);
            assert_eq!(skin["source_index_count"], 3);
            assert_eq!(skin["submeshes"], 3);
            assert_eq!(skin["palette_entries"], 2);
            assert_eq!(skin["frame_node"], 2);
            assert_eq!(skin["renderer_node"], i);
            assert_eq!(skin["root_bone_node"], 3);
            assert_eq!(skin["influence_dimension"], [2, 4][i]);
            assert_eq!(skin["authored_pairs"], [6, 12][i]);
            assert_eq!(skin["padding_pairs"], [6, 0][i]);
        }
        assert_eq!(report["memory"]["prepared_skin_logical_bytes"], 216);
        assert_eq!(report["memory"]["output_and_scratch_logical_bytes"], 144);
    }
}

#[test]
fn frame_nodes_follow_the_supplied_skin_order_for_one_or_two_skins() {
    let dir = tempfile::tempdir().unwrap();
    for (count, frames, expected) in [(2, "3,2", &[3, 2][..]), (1, "1", &[1][..])] {
        let mut input = fixtures::fixture();
        input.skins.truncate(count);
        write_cache(dir.path(), input);
        let output = client(dir.path())
            .args([CACHE, FILE, FRAMES, frames])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        let skins = report["skins"].as_array().unwrap();
        assert_eq!(skins.len(), count);
        for (skin, &node) in skins.iter().zip(expected) {
            assert_eq!(skin["frame_node"], node);
            assert_eq!(skin["output_positions"], 3);
        }
    }
}

#[test]
fn malformed_options_and_missing_companion_flags_are_cli_errors() {
    let dir = tempfile::tempdir().unwrap();
    let key = write_cache(dir.path(), fixtures::fixture());
    for args in [vec![CACHE, FILE], vec![FRAMES, "2,2"], vec![KEY, &key]] {
        failure(client(dir.path()).args(args).output().unwrap(), 2);
    }
    for frames in ["", "2,", ",2", "02,2", "2,2,2", "256", "+2", "2, 2", "２"] {
        failure(
            client(dir.path())
                .args([CACHE, FILE, FRAMES, frames])
                .output()
                .unwrap(),
            2,
        );
    }
    for bad_key in [
        key[..63].to_owned(),
        "0".repeat(65),
        "A".repeat(64),
        "z".repeat(64),
    ] {
        failure(
            client(dir.path())
                .args([CACHE, FILE, FRAMES, "2,2", KEY, &bad_key])
                .output()
                .unwrap(),
            2,
        );
    }
}

#[test]
fn cache_and_frame_admission_failures_publish_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let run = |file, frames| {
        client(dir.path())
            .args([CACHE, file, FRAMES, frames])
            .output()
            .unwrap()
    };
    failure(run(FILE, "2,2"), 1);
    failure(run(".", "2,2"), 1);
    let key = write_cache(dir.path(), fixtures::fixture());
    for frames in ["2", "2,4"] {
        let error = failure(run(FILE, frames), 1);
        assert!(error.contains("frame node"), "{error}");
    }
    let mut wrong = key.clone();
    wrong.replace_range(..1, if key.starts_with('0') { "1" } else { "0" });
    let error = failure(
        client(dir.path())
            .args([CACHE, FILE, FRAMES, "2,2", KEY, &wrong])
            .output()
            .unwrap(),
        1,
    );
    assert!(error.contains("expected generation mismatch"), "{error}");
    let path = dir.path().join(FILE);
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, bytes).unwrap();
    let error = failure(run(FILE, "2,2"), 1);
    assert!(error.contains("checksum mismatch"), "{error}");
}

#[test]
fn overflow_at_final_vertex_of_second_skin_publishes_no_partial_report() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = fixtures::fixture();
    // Sample the frame itself for this palette slot. Its world transform cancels,
    // leaving a finite bind which overflows only at the last authored point.
    let skin = &mut input.skins[1];
    skin.palette_nodes[0] = 2;
    skin.bind_rows_bits[0] = [
        1e35_f32, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ]
    .map(f32::to_bits);
    skin.positions_bits[2][0] = 1e5_f32.to_bits();
    let key = write_cache(dir.path(), input);
    let error = failure(
        client(dir.path())
            .args([CACHE, FILE, FRAMES, "2,2"])
            .output()
            .unwrap(),
        1,
    );
    let capture_error = failure(
        client(dir.path())
            .args(capture_args(&key))
            .output()
            .unwrap(),
        1,
    );
    for message in [error, capture_error] {
        assert!(
            message.contains("deformation skin 1") && message.contains("VertexFailure(2)"),
            "{message}"
        );
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn character_cache_conflicts_directly_with_each_existing_runtime_option() {
    let dir = tempfile::tempdir().unwrap();
    write_cache(dir.path(), fixtures::fixture());
    let options: &[&[&str]] = &[
        &["--audio-bank", "bank"],
        &["--collision-surfaces", "collision"],
        &["--effective-surfaces", "effective"],
        &["--terrain-surfaces", "terrain"],
        &["--audio-bank-test", "bank"],
        &["--audio-test-surface", "Tile"],
        &["--audio-surface", "Tile"],
        &["--audio-self-test"],
        &["--scene", "scene"],
        &["--headless"],
        &["--ticks", "120"],
        &["--workers", "2"],
        &["--frames", "1"],
        &["--player-smoke"],
        &["--realtime-player-smoke"],
        &["--smoke-move-ticks", "1"],
        &["--stance-smoke", "crouch"],
        &["--recreate-at-frame", "1"],
        &["--validation"],
        &["--gpu-timing"],
        &["--capture", "capture.png"],
        &["--uncapped"],
        &["--width", "1280"],
        &["--height", "720"],
        &["--report", "report.json"],
        &["--load", "world.json"],
        &["--save", "save.json"],
    ];
    for option in options {
        let output = client(dir.path())
            .args([CACHE, FILE, FRAMES, "2,2"])
            .args(*option)
            .output()
            .unwrap();
        let error = failure(output, 2);
        assert!(
            error.contains("cannot be used with")
                && error.contains(CACHE)
                && error.contains(option[0]),
            "{option:?}: {error}"
        );
    }
    for name in ["capture.png", "report.json", "save.json"] {
        assert!(!dir.path().join(name).exists());
    }
}

fn capture_args(key: &str) -> [&str; 10] {
    [
        "--character-capture-cache",
        FILE,
        FRAMES,
        "2,3",
        KEY,
        key,
        "--character-skin-ordinal",
        "0",
        "--character-png",
        "frame.png",
    ]
}

#[test]
fn capture_requires_full_selection_and_excludes_other_modes() {
    let dir = tempfile::tempdir().unwrap();
    let key = write_cache(dir.path(), fixtures::fixture());
    for missing in (0..10).step_by(2) {
        let mut args = capture_args(&key).to_vec();
        args.drain(missing..missing + 2);
        failure(client(dir.path()).args(args).output().unwrap(), 2);
    }
    for extra in [
        &[CACHE, FILE][..],
        &["--scene", "x"],
        &["--audio-self-test"],
        &["--capture", "generic.png"],
        &["--report", "log.json"],
        &["--headless"],
        &["--frames", "1"],
        &["--save", "save.json"],
    ] {
        failure(
            client(dir.path())
                .args(capture_args(&key))
                .args(extra)
                .output()
                .unwrap(),
            2,
        );
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn capture_rejects_bad_key_ordinal_or_output_before_vulkan() {
    let dir = tempfile::tempdir().unwrap();
    let key = write_cache(dir.path(), fixtures::fixture());
    fs::write(dir.path().join("existing.png"), b"keep").unwrap();
    let other = "0".repeat(64);
    for (index, value, expected) in [
        (5, other.as_str(), "generation mismatch"),
        (7, "2", "ordinal"),
        (9, "existing.png", "already exists"),
        (9, "../escape.png", "simple PNG"),
    ] {
        let mut args = capture_args(&key);
        args[index] = value;
        let error = failure(
            client(dir.path())
                .args(args)
                .arg("--validation")
                .output()
                .unwrap(),
            1,
        );
        assert!(error.contains(expected), "{error}");
    }
    assert_eq!(fs::read(dir.path().join("existing.png")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
#[ignore = "requires a window, Vulkan validation and the GPU lock"]
fn capture_second_mesh_through_the_normal_client() {
    let root = std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap();
    let dir = tempfile::tempdir_in(root).unwrap();
    let key = write_cache(dir.path(), fixtures::fixture());
    let mut args = capture_args(&key);
    args[7] = "1";
    let output = Command::new(env!("CARGO_BIN_EXE_native-client"))
        .current_dir(dir.path())
        .env("UNTURNED_AGENT_OUTPUTS", dir.path())
        .args(args)
        .arg("--validation")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["cache_generation"], key);
    assert_eq!(report["frame_nodes"], json!([2, 3]));
    assert_eq!(report["selected_skin_ordinal"], 1);
    assert_eq!(report["plan_mesh_slot"], 0);
    assert_eq!(report["renderer_identity"]["path_id"], "31");
    assert_eq!(report["mesh_identity"]["path_id"], "41");
    assert_eq!(report["frame_node"], 3);
    // Independent source-space equations from the bridge fixture give native
    // world corners (41,2.5,-3.5), (27.5,-6.5,3.5), (5,-7.25,-0.5).
    // Choosing the first mesh instead would center on (24.5,-4.25,-0.25).
    for (axis, expected) in [23.0, -2.375, 0.0].into_iter().enumerate() {
        let actual = report["target"][axis].as_f64().unwrap();
        assert!((actual - expected).abs() < 1e-4);
    }
    let stats = &report["character_stats"];
    let draws = stats["completed_draws"].as_u64().unwrap();
    let attempts = report["draw_attempts"].as_u64().unwrap();
    assert!((1..=3).contains(&attempts) && (1..=attempts).contains(&draws));
    for count in ["submitted_draws", "submitted_frames", "completed_frames"] {
        assert_eq!(stats[count], draws);
    }
    assert_eq!(
        report["validation_after_drop"],
        json!({
            "enabled": true, "errors": 0, "warnings": 0, "character_cleanup_losses": 0
        })
    );
    let png = fs::read(dir.path().join("frame.png")).unwrap();
    assert_eq!(report["png"]["sha256"], native_assets::source::sha256(&png));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

fn world_args(key: &str) -> [&str; 14] {
    [
        "--character-world-cache",
        FILE,
        KEY,
        key,
        "--character-skin-ordinal",
        "0",
        "--character-world-root",
        "3",
        "--character-observer",
        "3,2,14,0,1,10",
        "--character-png",
        "world.png",
        "--frames",
        "5",
    ]
}

#[test]
fn world_requires_explicit_root_generation_observer_and_final_output() {
    let dir = tempfile::tempdir().unwrap();
    let key = write_cache(dir.path(), fixtures::fixture());
    for missing in (0..14).step_by(2) {
        let mut args = world_args(&key).to_vec();
        args.drain(missing..missing + 2);
        failure(client(dir.path()).args(args).output().unwrap(), 2);
    }
    for conflict in [
        &["--headless"][..],
        &["--capture", "conflict.png"],
        &["--report", "conflict.json"],
        &[CACHE, FILE, FRAMES, "3,3"],
        &[FRAMES, "3,3"],
        &["--character-capture-cache", FILE],
        &["--save", "save.json"],
        &["--load", "load.json"],
        &["--audio-self-test"],
    ] {
        failure(
            client(dir.path())
                .args(world_args(&key))
                .args(conflict)
                .output()
                .unwrap(),
            2,
        );
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn world_rejects_bad_inputs_before_window_creation_and_preserves_destinations() {
    let dir = tempfile::tempdir().unwrap();
    let key = write_cache(dir.path(), fixtures::fixture());
    let run = |args: [&str; 14]| failure(client(dir.path()).args(args).output().unwrap(), 1);
    assert!(run(world_args(&key)).contains("sole parentless"));
    for (flag, size) in [("--width", "1025"), ("--height", "769")] {
        let err = failure(
            client(dir.path())
                .args(world_args(&key))
                .args([flag, size])
                .output()
                .unwrap(),
            1,
        );
        assert!(err.contains("extent is out of bounds"), "{err}");
    }
    let mut data = fixtures::fixture();
    data.nodes[2].parent = Some(3);
    data.nodes[3].scale_bits = [1_f32.to_bits(); 3];
    let single = write_cache(dir.path(), data);
    assert!(run(world_args(&key)).contains("generation mismatch"));
    fs::write(dir.path().join("world.png"), b"keep").unwrap();
    for (index, bad, expected) in [
        (5, "2", "ordinal"),
        (7, "0", "sole parentless"),
        (11, "../out.png", "simple PNG"),
        (11, "world.png", "already exists"),
        (9, "-4,2,14,0,1,10", "already exists"),
        (13, "60001", "60000"),
    ] {
        let mut args = world_args(&single);
        args[index] = bad;
        let error = run(args);
        assert!(error.contains(expected), "{error}");
    }
    assert_eq!(fs::read(dir.path().join("world.png")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn swing_requires_world_and_rejects_bad_tracks_before_window_creation() {
    let dir = tempfile::tempdir().unwrap();
    let mut data = fixtures::fixture();
    data.nodes[2].parent = Some(3);
    data.nodes[3].scale_bits = [1_f32.to_bits(); 3];
    let key = write_cache(dir.path(), data);
    let flag = "--character-pose-swing";
    failure(
        client(dir.path())
            .args([flag, "1,z,30,8"])
            .output()
            .unwrap(),
        2,
    );
    for value in [
        "",
        "1,y,90",
        "1,x,30,1,1",
        "256,x,30,5",
        "1,w,45,2",
        "1,x,NaN,3",
        "1,y,5e-44,3",
        "1,x,-inf,3",
        "1,z,181,4",
        "1,y,0,9",
        "2,x,45,0",
        "1,z,-60,30001",
        "1,z,45,2/",
        "/1,z,45,2",
        "1,z,45,2/2,x,45,0",
        "1,z,45,2/2,x,NaN,3",
        "1,z,45,2/1,x,-45,3",
        "1,z,45,2/2,x,45,3/0,y,-45,1",
    ] {
        failure(
            client(dir.path())
                .args(world_args(&key))
                .args([flag, value])
                .output()
                .unwrap(),
            2,
        );
    }
    for (value, message) in [
        ("3,x,90,4", "non-root"),
        ("4,z,-90,4", "outside the skeleton"),
        ("1,x,45,4/3,z,90,8", "non-root"),
        ("1,x,45,4/4,z,90,8", "outside the skeleton"),
    ] {
        let err = failure(
            client(dir.path())
                .args(world_args(&key))
                .args([flag, value])
                .output()
                .unwrap(),
            1,
        );
        assert!(err.contains(message), "{err}");
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn joint_clip_is_bounded_generation_locked_and_validated_before_the_window() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let mut data = fixtures::fixture();
    data.nodes[2].parent = Some(3);
    data.nodes[3].scale_bits = [1_f32.to_bits(); 3];
    let key = write_cache(dir.path(), data);
    let flag = "--character-pose-clip";
    let name = "joint.json";
    let path = dir.path().join(name);
    let run = |arg: &str| {
        client(dir.path())
            .args(world_args(&key))
            .args([flag, arg])
            .output()
            .unwrap()
    };
    failure(client(dir.path()).args([flag, name]).output().unwrap(), 2);
    failure(
        client(dir.path())
            .args(world_args(&key))
            .args([flag, name, "--character-pose-swing", "1,z,45,5"])
            .output()
            .unwrap(),
        2,
    );
    assert!(failure(run("."), 1).contains("regular file"));
    assert!(failure(run(name), 1).contains("Inspecting character clip"));
    const LIMIT: usize = 68 * 1024;
    for length in [0, LIMIT + 1] {
        fs::write(&path, vec![b' '; length]).unwrap();
        assert!(failure(run(name), 1).contains("clip file length"));
    }
    // At the limit the parser must read the file and reject its syntax.
    fs::write(&path, vec![b' '; LIMIT]).unwrap();
    assert!(failure(run(name), 1).contains("Invalid joint clip"));

    let track = json!({"node":1,"channel":"tx","keys":[[0,0,0,0],[4,2,0,0],[8,0,0,0]]});
    let valid =
        json!({"schema":1,"generation":key,"duration_ticks":8,"playback":"loop","tracks":[track]});
    let mut cases = vec![(json!([1, key, 8, "loop", [track]]), "Invalid joint clip")];
    for (field, value, reason) in [
        ("schema", json!(2), "schema"),
        ("generation", json!("0".repeat(64)), "generation mismatch"),
        ("generation", json!("00"), "hexadecimal"),
        ("duration_ticks", json!(0), "Duration"),
        ("tracks", json!([]), "tracks"),
        ("tracks", json!([track, track]), "Duplicate"),
        ("tracks", json!(vec![track.clone(); 65]), "tracks"),
        ("playback", json!("repeat"), "Invalid joint clip"),
        ("playback", json!({"loop":null}), "Invalid joint clip"),
        (
            "tracks",
            json!([[1, "tx", [[0, 0, 0, 0], [8, 0, 0, 0]]]]),
            "Invalid joint clip",
        ),
        ("unknown", json!(0), "Invalid joint clip"),
    ] {
        let mut bad = valid.clone();
        bad[field] = value;
        cases.push((bad, reason));
    }
    for (field, value, reason) in [
        ("node", json!(3), "root"),
        ("node", json!(4), "outside skeleton"),
        ("channel", json!("w"), "Invalid joint clip"),
        ("channel", json!({"tx":null}), "Invalid joint clip"),
        ("keys", json!([[0, 0, 0, 0]]), "key budget"),
        (
            "keys",
            json!([[0, 0, 0, 0], [8, 0, 0, 0], [8, 0, 0, 0]]),
            "time must strictly increase",
        ),
        ("keys", json!([[0, 0, 0, 0], [8, 1, 0, 0]]), "OpenLoop"),
        ("keys", json!([[0, 0, 0, 0], [9, 0, 0, 0]]), "KeyRange"),
        (
            "keys",
            json!([[0, 0, 0], [8, 0, 0, 0]]),
            "Invalid joint clip",
        ),
    ] {
        let mut bad = valid.clone();
        bad["tracks"][0][field] = value;
        cases.push((bad, reason));
    }
    for (bad, reason) in cases {
        fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
        let err = failure(run(name), 1);
        assert!(err.contains(reason), "{reason}: {err}");
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn joint_clip_walk_requires_idle_and_two_loops_of_the_same_generation() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let mut data = fixtures::fixture();
    data.nodes[2].parent = Some(3);
    data.nodes[3].scale_bits = [1_f32.to_bits(); 3];
    let key = write_cache(dir.path(), data);
    let walk = "--character-walk-clip";
    let idle = "--character-pose-clip";
    failure(
        client(dir.path())
            .args(world_args(&key))
            .args([walk, "walk.json"])
            .output()
            .unwrap(),
        2,
    );
    let valid = json!({"schema":1,"generation":key,"duration_ticks":8,"playback":"loop",
        "tracks":[{"node":1,"channel":"ty","keys":[[0,0,0,0],[8,0,0,0]]}]});
    fs::write(dir.path().join("idle.json"), valid.to_string()).unwrap();
    for (field, value, message) in [
        ("generation", json!("0".repeat(64)), "generation mismatch"),
        ("playback", json!("once"), "must both loop"),
    ] {
        let mut bad = valid.clone();
        bad[field] = value;
        fs::write(dir.path().join("walk.json"), bad.to_string()).unwrap();
        let err = failure(
            client(dir.path())
                .args(world_args(&key))
                .args([idle, "idle.json", walk, "walk.json"])
                .output()
                .unwrap(),
            1,
        );
        assert!(err.contains(message), "{err}");
    }
}

const UV: &str = "--character-uv";
const UV_FILE: &str = "two skins.uv";

fn uv_pair_bytes(input: CacheInput) -> Vec<u8> {
    use native_assets::{
        character_uv::{CharacterUvView, SkinUvInput},
        uv_stream,
    };

    let cache = PositionOnlyCharacterCache::try_new(input).unwrap();
    let coordinates = [
        [[0., 0.], [1., 0.], [0., 1.]],
        [[0.5, 1.], [1., 0.5], [-0.25, 0.]],
    ];
    let inputs: Vec<_> = cache
        .data()
        .skins
        .iter()
        .enumerate()
        .map(|(ordinal, skin)| SkinUvInput {
            ordinal,
            renderer: &skin.renderer,
            mesh: &skin.mesh,
            uv: &coordinates[ordinal],
        })
        .collect();
    let view = CharacterUvView::validate(&cache, *cache.generation(), &inputs).unwrap();
    uv_stream::encode(&view).unwrap()
}

#[test]
fn uv_pair_is_optional_and_reports_only_admitted_coordinate_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let key = write_cache(dir.path(), fixtures::fixture());
    fs::write(dir.path().join(UV_FILE), uv_pair_bytes(fixtures::fixture())).unwrap();
    for with_uv in [false, true] {
        let mut command = client(dir.path());
        command.args([CACHE, FILE, FRAMES, "2,2", KEY, &key]);
        if with_uv {
            command.args([UV, UV_FILE]);
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        if with_uv {
            assert_eq!(report["uv_pair"]["vertex_counts"], json!([3, 3]));
            assert_eq!(report["uv_pair"]["logical_bytes"], 48);
        } else {
            assert!(report.get("uv_pair").is_none());
        }
    }
}

#[test]
fn uv_pair_requires_pinned_generation_and_frame_nodes() {
    let dir = tempfile::tempdir().unwrap();
    let key = write_cache(dir.path(), fixtures::fixture());
    for companion in [[FRAMES, "2,2"], [KEY, key.as_str()]] {
        failure(
            client(dir.path())
                .args([CACHE, FILE, UV, UV_FILE])
                .args(companion)
                .output()
                .unwrap(),
            2,
        );
    }
}

#[test]
fn uv_pair_rejects_another_cache_and_corrupted_second_skin_without_a_report() {
    let dir = tempfile::tempdir().unwrap();
    let key = write_cache(dir.path(), fixtures::fixture());
    let mut other = fixtures::fixture();
    other.provenance.geometry[0] ^= 1;
    let mut corrupted = uv_pair_bytes(fixtures::fixture());
    // Change the final coordinate just before the 32-byte digest.
    let last_coordinate = corrupted.len() - 33;
    corrupted[last_coordinate] ^= 1;
    for bytes in [uv_pair_bytes(other), corrupted] {
        fs::write(dir.path().join(UV_FILE), bytes).unwrap();
        failure(
            client(dir.path())
                .args([CACHE, FILE, FRAMES, "2,2", KEY, &key, UV, UV_FILE])
                .output()
                .unwrap(),
            1,
        );
    }
}

fn world_surface_input() -> CacheInput {
    let mut data = fixtures::fixture();
    data.nodes[2].parent = Some(3);
    data.nodes[3].scale_bits = [1_f32.to_bits(); 3];
    data
}

#[test]
fn uv_pair_world_requires_complete_colour_options() {
    let dir = tempfile::tempdir().unwrap();
    let key = write_cache(dir.path(), world_surface_input());
    let options = [
        [UV, UV_FILE],
        ["--character-colour", "colours.bin"],
        ["--character-colour-sha256", &key],
        ["--character-image-sha256", &key],
    ];
    for skip in 0..options.len() {
        let mut cmd = client(dir.path());
        cmd.args(world_args(&key));
        for (i, pair) in options.iter().enumerate() {
            if i != skip {
                cmd.args(pair);
            }
        }
        let error = failure(cmd.output().unwrap(), 2);
        assert!(error.contains(options[skip][0]), "{error}");
    }
    let error = failure(
        client(dir.path())
            .args(world_args(&key))
            .args([UV, UV_FILE])
            .output()
            .unwrap(),
        1,
    );
    assert!(error.contains("World UV requires"), "{error}");
    assert!(!dir.path().join("world.png").exists());
}

fn world_colour_pair(uv: &[u8]) -> (Vec<u8>, [String; 2]) {
    use native_assets::{source::sha256, surface_payload::uv_sha256};
    let mut file = b"SURFRG01".to_vec();
    file.extend_from_slice(&uv[8..40]);
    file.extend_from_slice(&uv_sha256(uv));
    file.extend_from_slice(&2u32.to_le_bytes());
    let image = |red| [1, 0, 0, 0, 1, 0, 0, 0, red, 20, 30, 255];
    for ordinal in 0..2u8 {
        let data = image(ordinal);
        file.extend_from_slice(&u32::from(ordinal).to_le_bytes());
        file.extend_from_slice(&data[..8]);
        file.extend_from_slice(&uv_sha256(&data));
        file.extend_from_slice(&data[8..]);
    }
    (file, [sha256(&image(0)), sha256(&image(1))])
}

#[test]
fn uv_pair_world_checks_file_uv_selected_key_and_unselected_image_before_window() {
    use native_assets::source::sha256;
    let dir = tempfile::tempdir().unwrap();
    let key = write_cache(dir.path(), world_surface_input());
    let uv = uv_pair_bytes(world_surface_input());
    fs::write(dir.path().join(UV_FILE), &uv).unwrap();
    let (mut file, [first, second]) = world_colour_pair(&uv);
    let check = |file: &[u8], digest: &str, selected: &str, expected: &str| {
        fs::write(dir.path().join("colours.bin"), file).unwrap();
        let err = failure(
            client(dir.path())
                .args(world_args(&key))
                .args([
                    UV,
                    UV_FILE,
                    "--character-colour",
                    "colours.bin",
                    "--character-colour-sha256",
                    digest,
                    "--character-image-sha256",
                    selected,
                ])
                .output()
                .unwrap(),
            1,
        );
        assert!(err.contains(expected), "{err}");
        assert!(!dir.path().join("world.png").exists());
    };
    check(&file, &key, &first, "colour file SHA-256 mismatch");
    check(
        &file,
        &sha256(&file),
        &second,
        "selected surface image key differs",
    );
    file[40] ^= 1;
    check(&file, &sha256(&file), &first, "UV file SHA-256 mismatch");
    file[40] ^= 1;
    let last_pixel = file.len() - 4;
    file[last_pixel] ^= 1;
    check(
        &file,
        &sha256(&file),
        &first,
        "image SHA-256 mismatch for skin 1",
    );
}

const PREVIEW_FILE: &str = "model/preview.json";

fn preview_args(key: &str) -> [&str; 10] {
    [
        "--character-preview",
        PREVIEW_FILE,
        "--character-preview-sha256",
        key,
        "--character-observer",
        "3,2,14,0,1,10",
        "--character-png",
        "world.png",
        "--frames",
        "5",
    ]
}

#[test]
fn preview_descriptor_requires_a_pinned_exclusive_world_selection() {
    let dir = tempfile::tempdir().unwrap();
    let key = "0".repeat(64);
    let args = preview_args(&key);
    // A standalone digest must never be reported for a manual preview.
    failure(
        client(dir.path())
            .args(world_args(&key))
            .args(["--character-preview-sha256", &key])
            .output()
            .unwrap(),
        2,
    );
    for missing in (0..args.len()).step_by(2) {
        let mut partial = args.to_vec();
        partial.drain(missing..missing + 2);
        failure(client(dir.path()).args(partial).output().unwrap(), 2);
    }
    for conflict in [
        &["--character-world-cache", FILE][..],
        &["--character-world-root", "3"],
        &["--character-skin-ordinal", "0"],
        &[KEY, &key],
        &[UV, UV_FILE],
        &[FRAMES, "3,3"],
        &["--character-colour", "colour.rgba"],
        &["--character-colour-sha256", &key],
        &["--character-image-sha256", &key],
        &["--character-walk-clip", "walk.json"],
        &["--character-pose-clip", "idle.json"],
        &["--character-pose-swing", "1,z,30,8"],
        &[CACHE, FILE, FRAMES, "3,3"],
        &["--character-capture-cache", FILE, FRAMES, "3,3"],
        &["--headless"],
        &["--capture", "conflict.png"],
        &["--report", "conflict.json"],
    ] {
        failure(
            client(dir.path())
                .args(args)
                .args(conflict)
                .output()
                .unwrap(),
            2,
        );
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn preview_descriptor_pins_each_companion_before_opening_a_window() {
    use native_assets::source::sha256;
    let dir = tempfile::tempdir().unwrap();
    let model = dir.path().join("model");
    fs::create_dir(&model).unwrap();
    let key = write_cache(&model, world_surface_input());
    fs::rename(model.join(FILE), model.join("positions.bin")).unwrap();
    let uv = uv_pair_bytes(world_surface_input());
    let (colour, [first, second]) = world_colour_pair(&uv);
    fs::write(model.join("mesh.uv"), uv).unwrap();
    fs::write(model.join("colour.rgba"), &colour).unwrap();
    let clip = |channel: &str| {
        json!({"schema":1,"generation":key,"duration_ticks":8,"playback":"loop",
            "tracks":[{"node":1,"channel":channel,"keys":[[0,0,0,0],[8,0,0,0]]}]})
        .to_string()
    };
    let idle = clip("ty");
    let walk = clip("tx");
    fs::write(model.join("idle.json"), &idle).unwrap();
    fs::write(model.join("walk.json"), &walk).unwrap();
    let descriptor = json!({
        "schema": 1, "generation": key, "root": 3, "skin_ordinal": 0,
        "colour_sha256": sha256(&colour), "image_sha256": first,
        "idle_sha256": sha256(idle.as_bytes()), "walk_sha256": sha256(walk.as_bytes())
    });
    let check = |data: &Value, expected: &str, reason: &str| {
        fs::write(dir.path().join(PREVIEW_FILE), data.to_string()).unwrap();
        let err = failure(
            client(dir.path())
                .args(preview_args(expected))
                .output()
                .unwrap(),
            1,
        );
        assert!(err.contains(reason), "{reason}: {err}");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    };
    check(&descriptor, &key, "preview SHA-256 mismatch");

    // Re-pin the descriptor so each failure has to come from a companion check.
    for (field, wrong, reason) in [
        ("generation", "0".repeat(64), "generation mismatch"),
        (
            "idle_sha256",
            sha256(walk.as_bytes()),
            "idle SHA-256 mismatch",
        ),
        (
            "walk_sha256",
            sha256(idle.as_bytes()),
            "walk SHA-256 mismatch",
        ),
        ("colour_sha256", key, "colour file SHA-256 mismatch"),
        ("image_sha256", second, "selected surface image key differs"),
    ] {
        let mut bad = descriptor.clone();
        bad[field] = Value::String(wrong);
        check(&bad, &sha256(bad.to_string().as_bytes()), reason);
    }
}
