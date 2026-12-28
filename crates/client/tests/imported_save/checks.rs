//! Compare committed state, independently of process-local frame counters.
use native_engine::simulation::SessionSave;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Check<T> = Result<T, &'static str>;
type Items = BTreeMap<u64, u64>;

pub(super) struct Snapshot {
    session: Value,
    items: Items,
}

fn inventory(state: &Value) -> Check<Items> {
    let kit = &state["kit"];
    let next = kit["next_id"].as_u64().ok_or("missing item cursor")?;
    let mut items = Items::new();
    let mut ground = BTreeSet::new();
    for field in ["items", "distant"] {
        for item in kit[field].as_array().ok_or("missing item list")? {
            let id = item["id"].as_u64().ok_or("missing item id")?;
            let kind = item["kind"].as_u64().ok_or("missing definition")?;
            if id == 0 || id >= next || items.insert(id, kind).is_some() {
                return Err("invalid or duplicate item id");
            }
            // InventoryCatalog::player_pages reserves page 8 for Nearby.
            if item["place"]["page"] == 8 {
                ground.insert(id);
            } else if field == "distant" {
                return Err("distant item outside ground page");
            }
        }
    }
    let selected = kit["quick"]["items"][0].as_u64().ok_or("empty hotkey 3")?;
    if !items.contains_key(&selected)
        || ground.contains(&selected)
        || kit["quick"]["selected"] != selected
        || kit["in_hand"] != selected
    {
        return Err("hotkey 3 did not stay selected and held");
    }
    if ground.is_empty() {
        return Err("expected physical drops");
    }
    for phase in ["active", "pending", "sleeping"] {
        for body in state["physics"][phase]
            .as_array()
            .ok_or("missing body list")?
        {
            if !ground.remove(&body["id"].as_u64().ok_or("missing body id")?) {
                return Err("duplicate or unowned body");
            }
        }
    }
    if !ground.is_empty() {
        return Err("missing ground body");
    }
    Ok(items)
}

fn view(view: &Value, third: bool) -> Check<()> {
    let vision = &view["vision"];
    let controls = &vision["controls"];
    if view["third_person"] != third
        || view["left_shoulder"] != false
        || view["loot_seed"] != 42
        || view["desired"] != "stand"
        || !view["yaw"].is_number()
        || !view["pitch"].is_number()
        || !vision["revision"].is_u64()
        || !vision["rng"]["state"].is_u64()
        || !controls["swap"].is_boolean()
        || ["right", "forward", "yaw", "pitch"]
            .iter()
            .any(|k| !matches!(controls[*k].as_f64(), Some(-1.0 | 1.0)))
    {
        return Err("invalid saved controls or camera");
    }
    Ok(())
}

pub(super) fn inspect(
    mut file: Value,
    report: &Value,
    content: &Value,
    third: bool,
    frames: u64,
    tick: u64,
) -> Check<Snapshot> {
    if !file["sha256"]
        .as_str()
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        || file["session"]["schema"] != 4
        || &file["session"]["content"] != content
    {
        return Err("invalid save envelope or content identity");
    }
    let session = file["session"].take();
    view(&session["view"], third)?;
    let state = &session["state"];
    let saved = SessionSave::deserialize(state).map_err(|_| "invalid SessionSave")?;
    if saved.world().tick != tick
        || report["ticks"] != tick
        || report["checksum"] != saved.world().checksum()
        || report["presented_frames"] != frames
    {
        return Err("unexpected world tick, checksum or presentation count");
    }
    let camera = &report["character_world"]["player_view"];
    if report["mode"] != "vulkan"
        || !report["gpu"].as_str().is_some_and(|s| !s.is_empty())
        || !report["scene"]["map"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
        || report["player"]["scripted"] != true
        || report["character_world"]["live"] != true
        || camera["body_visible"] != third
        || camera["hidden_frames"] != if third { 0 } else { frames }
        || camera["shoulder"].as_f64() != Some(1.)
    {
        return Err("expected the scripted scene and the saved camera on every frame");
    }
    let memory = &report["gpu_after_shutdown"]["total"];
    if report["validation_enabled"] != true
        || report["validation_errors"] != 0
        || report["validation_warnings"] != 0
        || report["cleanup_device_losses"] != 0
        || memory["current_bytes"] != 0
        || memory["current_count"] != 0
        || report["input_overflows"] != 0
    {
        return Err("missing or failed validation, input or cleanup counters");
    }
    let items = inventory(state)?;
    Ok(Snapshot { session, items })
}

pub(super) fn compare(whole: &Snapshot, first: &Snapshot, resumed: &Snapshot) -> Check<usize> {
    if first.items != resumed.items || whole.items != resumed.items {
        return Err("item identities changed during movement");
    }
    if whole.session["state"] != resumed.session["state"] {
        return Err("resumed session.state differs");
    }
    if whole.session["view"] != resumed.session["view"] {
        return Err("resumed session.view differs");
    }
    Ok(whole.items.len())
}

pub(super) fn rejected(
    code: Option<i32>,
    out: &[u8],
    err: &[u8],
    before: &[u8],
    after: &[u8],
) -> Check<()> {
    if before.is_empty() || before != after {
        return Err("foreign profile changed the slot");
    }
    if code != Some(1)
        || !out.is_empty()
        || !String::from_utf8_lossy(err)
            .contains("saved scene, inventory profile, rules or schema mismatch")
    {
        return Err("expected the specific profile mismatch without a success report");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::{
        Simulator, World,
        inventory::actor::Scenario,
        simulation::{Command, Scene, Session},
    };
    use serde_json::json;

    fn rules() -> Scenario {
        // One carried item and a separate, distant instance of the same kind.
        let profile = json!({
            "schema":1,"hands":{"page":2,"size":[3,1]},"nearby":{"page":8,"size":[8,3]},
            "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":true,"equip_ticks":30,
                "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.18,0.],"pivot":[0.,0.,0.],"height":0.18}}],
            "items":[{"id":1,"kind":13,"place":{"page":2,"cell":[0,0]}}],
            "shortcuts":[1,null,null,null,null,null,null,null],
            "spawns":[{"kind":13,"position":[64.,0.,32.],"yaw":0.,"quality":80,"fill_percent":100}]
        });
        Scenario::load(&serde_json::to_vec(&profile).unwrap()).unwrap()
    }

    fn content() -> Value {
        json!({"scene":vec![1u8;32],"inventory":vec![2u8;32],"rules":vec![3u8;32]})
    }

    fn sample(third: bool, resume: Option<&Value>, frames: u64) -> (Value, Value) {
        let rules = rules();
        let mut game = match resume {
            Some(file) => SessionSave::deserialize(&file["session"]["state"])
                .unwrap()
                .restore(&rules)
                .unwrap(),
            None => Session::new(World::demo(42, 0), &rules).unwrap(),
        };
        let sim = Simulator::new(1).unwrap();
        for _ in 0..frames {
            let tick = game.world().tick + 1;
            let input = Command {
                axes: [0, 1000],
                third_person: third,
                sprint: true,
                slot: (tick == 1).then_some(2),
                ..Default::default()
            };
            game.step(&sim, tick, input, &Scene::default()).unwrap();
        }
        let session = json!({
            "schema":4,"content":content(),"state":game.freeze(),
            "view":{"desired":"stand","yaw":0.0,"pitch":0.0,"loot_seed":42,
                "third_person":third,"left_shoulder":false,
                "vision":{"revision":0,"controls":{"right":1.,"forward":1.,"yaw":1.,"pitch":1.,"swap":false},
                    "rng":{"state":7}}}
        });
        let hash = native_assets::source::sha256(&serde_json::to_vec(&session).unwrap());
        let file = json!({"session":session,"sha256":hash});
        let report = json!({
            "mode":"vulkan","gpu":"fixture","scene":{"map":"fixture"},"player":{"scripted":true},
            "ticks":game.world().tick,"checksum":game.world().checksum(),"presented_frames":frames,
            "character_world":{"live":true,"player_view":{"body_visible":third,"shoulder":1.,
                "hidden_frames":if third {0} else {frames}}},
            "input_overflows":0,"validation_enabled":true,"validation_errors":0,
            "validation_warnings":0,"cleanup_device_losses":0,
            "gpu_after_shutdown":{"total":{"current_bytes":0,"current_count":0}}
        });
        (
            serde_json::from_slice(&serde_json::to_vec(&file).unwrap()).unwrap(),
            report,
        )
    }

    #[test]
    fn continuous_and_restored_engine_states_match_for_both_views() {
        for third in [false, true] {
            let (whole, a) = sample(third, None, 24);
            let (first, b) = sample(third, None, 12);
            let (last, c) = sample(third, Some(&first), 12);
            let whole = inspect(whole, &a, &content(), third, 24, 24).unwrap();
            let first = inspect(first, &b, &content(), third, 12, 12).unwrap();
            let last = inspect(last, &c, &content(), third, 12, 24).unwrap();
            assert_eq!(compare(&whole, &first, &last), Ok(2));
        }
    }

    #[test]
    fn absent_fields_and_wrong_profile_or_camera_cannot_pass_even_twice() {
        let (file, report) = sample(true, None, 12);
        for path in [
            "/sha256",
            "/session/schema",
            "/session/content/scene/0",
            "/session/content/rules",
            "/session/state/world/tick",
            "/session/state/physics/pending",
            "/session/state/kit/distant",
            "/session/view/vision/controls/forward",
            "/session/view/vision/rng/state",
            "/session/view/desired",
            "/session/view/left_shoulder",
        ] {
            let mut bad = file.clone();
            *bad.pointer_mut(path).unwrap() = Value::Null;
            assert!(
                inspect(bad, &report, &content(), true, 12, 12).is_err(),
                "{path}"
            );
        }
        let mut foreign = content();
        foreign["inventory"][0] = json!(99);
        assert!(inspect(file.clone(), &report, &foreign, true, 12, 12).is_err());
        assert!(inspect(file, &report, &content(), false, 12, 12).is_err());
    }

    #[test]
    fn report_must_confirm_absolute_tick_local_presentations_camera_and_cleanup() {
        let (file, report) = sample(false, None, 24);
        for (path, value) in [
            ("/mode", json!("headless")),
            ("/ticks", json!(12)),
            ("/presented_frames", json!(23)),
            ("/checksum", Value::Null),
            ("/validation_enabled", json!(false)),
            ("/validation_errors", json!(1)),
            ("/validation_warnings", Value::Null),
            ("/cleanup_device_losses", json!(1)),
            ("/gpu_after_shutdown/total/current_count", json!(1)),
            ("/character_world/player_view/body_visible", json!(true)),
            ("/character_world/player_view/hidden_frames", json!(23)),
        ] {
            let mut bad = report.clone();
            *bad.pointer_mut(path).unwrap() = value;
            assert!(
                inspect(file.clone(), &bad, &content(), false, 24, 24).is_err(),
                "{path}"
            );
        }
    }

    #[test]
    fn duplicate_instances_bodies_and_lost_selection_fail_locally() {
        let (file, report) = sample(false, None, 12);
        let state = &file["session"]["state"];
        let duplicate = state["kit"]["items"][0].clone();
        let mut bad = file.clone();
        bad["session"]["state"]["kit"]["distant"]
            .as_array_mut()
            .unwrap()
            .push(duplicate);
        assert!(matches!(
            inspect(bad, &report, &content(), false, 12, 12),
            Err("invalid or duplicate item id")
        ));
        let mut bad = file.clone();
        let motion = ["active", "pending", "sleeping"]
            .into_iter()
            .find_map(|phase| state["physics"][phase].get(0))
            .unwrap();
        bad["session"]["state"]["physics"]["pending"]
            .as_array_mut()
            .unwrap()
            .push(motion.clone());
        assert!(matches!(
            inspect(bad, &report, &content(), false, 12, 12),
            Err("duplicate or unowned body")
        ));
        let mut bad = file;
        bad["session"]["state"]["kit"]["in_hand"] = Value::Null;
        assert!(inspect(bad, &report, &content(), false, 12, 12).is_err());
    }

    #[test]
    fn comparison_checks_the_entire_state_and_view_and_the_intermediate_ids() {
        let (file, report) = sample(true, None, 12);
        let get = || inspect(file.clone(), &report, &content(), true, 12, 12).unwrap();
        let baseline = get();
        let mut changed = get();
        changed.session["state"]["kit"]["items"][0]["quality"] = json!(10);
        assert_eq!(
            compare(&baseline, &baseline, &changed),
            Err("resumed session.state differs")
        );
        let mut changed = get();
        changed.session["view"]["vision"]["rng"]["state"] = json!(8);
        assert_eq!(
            compare(&baseline, &baseline, &changed),
            Err("resumed session.view differs")
        );
        let mut changed = get();
        changed.items.insert(3, 13);
        assert!(compare(&baseline, &changed, &baseline).is_err());
    }

    #[test]
    fn foreign_slot_needs_the_expected_diagnostic_and_byte_preservation() {
        let err = b"native-client: saved scene, inventory profile, rules or schema mismatch\n";
        let bytes = b"previous save";
        assert!(rejected(Some(1), b"", err, bytes, bytes).is_ok());
        for code in [None, Some(0), Some(2)] {
            assert!(rejected(code, b"", err, bytes, bytes).is_err());
        }
        assert!(rejected(Some(1), b"", b"bad file", bytes, bytes).is_err());
        assert!(rejected(Some(1), b"{}", err, bytes, bytes).is_err());
        assert!(rejected(Some(1), b"", err, bytes, b"changed").is_err());
    }
}
