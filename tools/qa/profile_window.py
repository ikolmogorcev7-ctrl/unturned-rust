"""Probe a scripted window with no image readback in the measured interval."""
import os
from pathlib import Path

from profile_build import check, digest, strict, file_hash
import client_metrics

SCENARIOS = {"first": ("inventory", "first"), "third": ("normal", "right"),
             "first-walk": ("inventory", "first"), "third-walk": ("normal", "right")}


def files(scenario):
    root = Path(os.environ["NATIVE_INTERACTION_PROFILE"]).resolve(strict=True)
    inventory = root / SCENARIOS[scenario][0]
    return dict(preview=root / "player" / "preview.json", theme=root / "ui" / "player.json",
                inventory=inventory / "inventory.json", rules=inventory / "rules.json",
                scene=Path(os.environ["NATIVE_INTERACTION_SCENE"]).resolve(strict=True))


def inputs(paths):
    return {name: file_hash(path) for name, path in paths.items()}


def settings(scenario, workers, samples):
    walking = scenario.endswith("-walk")
    return dict(workers=workers, frames=samples + 30, width=1024, height=576,
                move_ticks=samples + 30 if walking else 90, shuttle_ticks=64 if walking else None,
                sprint=not walking, jump_tick=None if walking else 31,
                view=SCENARIOS[scenario][1], seed=42, hotkey=3, character_live=True,
                player_smoke=True, uncapped=True, gpu_timing=True, validation=False)


def command(executable, cfg, paths, hashes, slot):
    args = [str(executable), "--scene", str(paths["scene"]),
            "--save", str(slot), "--character-live", "--player-smoke", "--gpu-timing",
            "--uncapped", "--player-view", cfg["view"]]
    for name in ("width", "height", "frames", "workers"):
        args.extend(["--" + name, str(cfg[name])])
    args.extend(["--smoke-hotkey", str(cfg["hotkey"]), "--loot-seed", str(cfg["seed"])])
    args.extend(["--smoke-move-ticks", str(cfg["move_ticks"])])
    if not cfg["sprint"]:
        args.append("--smoke-walk")
    if cfg["shuttle_ticks"]:
        args.extend(["--smoke-shuttle-ticks", str(cfg["shuttle_ticks"])])
    for key, option in (("preview", "--character-preview"), ("theme", "--gesture-theme"),
                        ("inventory", "--inventory-profile")):
        args.extend([option, str(paths[key]), option + "-sha256", hashes[key]])
    return args


def exact(value, expected):
    return type(value) is type(expected) and value == expected


def travel(player, cfg):
    """Distinguish a short run followed by rest from a sustained walk."""
    check(isinstance(player, dict) and isinstance(player.get("scripted_travel"), dict),
          "scripted motion after warmup")
    samples = cfg["frames"] - 30
    driven = cfg["move_ticks"] - 30
    movement = player["scripted_travel"]
    check(exact(movement["driven_ticks"], driven) and
          exact(movement["sprint_ticks"], driven if cfg["sprint"] else 0), "movement input")
    check(exact(player["jumps_started"], int(cfg["jump_tick"] is not None)) and
          exact(movement["first_jump_tick"], cfg["jump_tick"]), "scripted jump")
    # These are observed input signs, independent of the requested route.
    span = cfg["shuttle_ticks"]
    turns = list(range(1 + span, cfg["frames"] + 1, span)) if span else []
    check(exact(movement["reversals"], len(turns)) and
          exact(movement["first_reversal_tick"], turns[0] if turns else None) and
          exact(movement["last_reversal_tick"], turns[-1] if turns else None) and
          exact(movement["backward_ticks"], samples // 2 if span else 0), "turns or direction")
    moved, stopped = movement["moved_ticks"], movement["longest_stop"]
    stalls, longest = player["horizontal_stall_ticks"], player["maximum_horizontal_stall_ticks"]
    # These pinned routes on Tutorial have no blocked steps. A single
    # missed displacement must not be hidden by a normal total distance.
    check(exact(moved, driven) and exact(stopped, samples - driven) and
          exact(stalls, 0) and exact(longest, 0), "movement counts")
    total, distance = player["horizontal_distance"], movement["distance_m"]
    check(all(type(v) in (float, int) and 0 < v <= 1e5 for v in (total, distance))
          and distance <= total, "traveled distance")
    if cfg["shuttle_ticks"]:
        # Normal walk at 4.5 m/s, 60 Hz. Allow small numeric differences.
        expected = 4.5 * samples / 60
        check(abs(distance - expected) < 0.05, "sustained walk")
    else:
        check(10 <= total <= 10.25 and abs(distance - 7) < 0.05, "short run then rest")
    return {**movement, "total_distance_m": total, "stalls": stalls, "longest_stall": longest}


def check_playback(state, cfg, rules, player):
    # This route selects a shortcut but never consumes, crafts or picks up.
    # Infer the expected instances from the pinned input, including sparse IDs.
    records = ("world", "player", "life", "gestures", "kit", "buttons", "physics")
    check(isinstance(state, dict) and all(isinstance(state.get(k), dict) for k in records)
          and type(state.get("cursor")) is int and type(state.get("recent")) is list
          and {"changed_id", "ack"} <= state.keys(), "session fields")
    check(isinstance(player, dict) and player.get("scripted") is True and
          exact(player["ticks"], cfg["frames"]), "scripted player")
    for record in (player, state["player"]):
        check(type(record.get("grounded")) is bool, "grounded")
        for key in ("position", "velocity"):
            vector = record.get(key)
            check(type(vector) is list and len(vector) == 3 and
                  all(type(v) in (float, int) and abs(v) < 1e38 for v in vector), key)
    check(all(player[key] == state["player"][key] for key in ("position", "velocity", "grounded")),
          "player at the last tick")
    kit = state["kit"]
    check(isinstance(rules, dict), "rules")
    expected = {item["id"]: item["kind"] for item in rules["items"]}
    page = rules["nearby"]["page"]
    on_ground = {i["id"] for i in rules["items"] if (i.get("place") or {}).get("page") == page}
    next_id = max(expected, default=0) + 1
    for spawn in rules.get("spawns", []):
        on_ground.add(next_id)
        expected[next_id] = spawn["kind"]
        next_id += 1
    items = kit["items"] + kit["distant"]
    check(all(type(i["id"]) is int and type(i["kind"]) is int for i in items)
          and len(items) == len(expected) and {i["id"]: i["kind"] for i in items} == expected
          and exact(kit["next_id"], next_id), "changed item identity")
    selected = rules["shortcuts"][cfg["hotkey"] - 3]
    check(type(selected) is int and selected in expected and exact(kit["in_hand"], selected)
          and exact(kit["quick"]["selected"], selected), "wrong held instance")
    ground = {i["id"] for i in items if i["place"] and i["place"]["page"] == page}
    check(ground == on_ground and all(i["id"] in ground for i in kit["distant"]),
          "unexpected ground ownership")
    bodies = [b["id"] for phase in ("active", "sleeping", "pending") for b in state["physics"][phase]]
    check(all(type(i) is int for i in bodies) and len(ground) == len(bodies) and set(bodies) == ground,
          "ground physics mismatch")


def slot_state(raw, cfg, hashes, rules, player):
    # The writer hashes the concrete serialized Session, including f32 values.
    # Do not re-encode these floats with a different JSON implementation.
    document = strict(raw)
    prefix = b'{"session":'
    body, flag, _ = raw[len(prefix):].rpartition(b',"sha256":')
    check(isinstance(document, dict) and set(document) == {"session", "sha256"} and
          raw.startswith(prefix) and flag and digest(body) == document["sha256"],
          "slot bytes or sum")
    session = document["session"]
    check(isinstance(session, dict) and exact(session.get("schema"), 4) and
          exact(session["state"]["world"]["tick"], cfg["frames"]), "slot tick")
    check_playback(session["state"], cfg, rules, player)
    view = session["view"]
    check(exact(view["third_person"], cfg["view"] == "right") and
          view["left_shoulder"] is False and exact(view["loot_seed"], cfg["seed"]), "slot view")
    for key in ("inventory", "rules", "scene", "preview"):
        sequence = (view["motion"]["preview"] if key == "preview"
                    else session["content"][key])
        check(isinstance(sequence, list) and len(sequence) == 32 and
              all(type(x) is int and 0 <= x < 256 for x in sequence) and
              bytes(sequence).hex() == hashes[key], "slot " + key)
    return document["sha256"]


def quality(report):
    """Settings observed on the selected device. Work counts stay diagnostic."""
    scene = report.get("scene")
    textures = report.get("texture_upload")
    character = report.get("character_world")
    check(all(isinstance(obj, dict) for obj in (scene, textures, character)),
          "missing scene, texture upload or character")
    camera = character.get("player_view")
    surface = character.get("surface")
    check(isinstance(camera, dict) and isinstance(surface, dict), "camera or character surface")
    names = {"map": scene.get("map"), "sampling": surface.get("sampling"),
             "world_cull": report.get("cull_mode"), "ground_cull": report.get("ground_cull"),
             "pose_policy": character.get("pose_policy"), "frame_policy": character.get("frame_policy")}
    check(all(isinstance(v, str) and v.strip() for v in names.values()), "quality or scene name")
    size = {name: textures.get(name) for name in ("side", "layers", "mip_levels")}
    check(all(type(v) is int and v > 0 for v in size.values()) and
          size["mip_levels"] <= size["side"].bit_length(), "texture dimensions")
    dimensions = scene.get("terrain_dimensions")
    check(type(dimensions) is list and len(dimensions) == 2 and
          all(type(v) is int and v >= 2 for v in dimensions), "terrain grid")
    view = {"vertical_fov_degrees": camera.get("vertical_fov_degrees"),
            "near": camera.get("near"), "anisotropy": textures.get("anisotropy")}
    check(all(type(v) in (float, int) and 0 < v < 1e6 for v in view.values()) and
          view["vertical_fov_degrees"] < 180 and view["anisotropy"] >= 1, "view or anisotropy")
    return {**names, **size, **view, "terrain_dimensions": dimensions}


def validate(report, slot, cfg, hashes, rules):
    data = client_metrics.extract(report)
    for field in ("width", "height", "workers"):
        check(exact(report.get(field), cfg[field]), field)
    check(exact(report["ticks"], cfg["frames"]) and exact(report["simulation_hz"], 60)
          and report["validation_enabled"] is cfg["validation"] and
          report["forced_swapchain_recreation"] is False, "window options")
    character = report["character_world"]
    check(isinstance(character, dict) and character.get("live") is True
          and character.get("png") is None, "not a live preview")
    check(character["preview_sha256"] == hashes["preview"], "rendered preview")
    check(character["extent"] == [cfg["width"], cfg["height"]] and
          exact(character["draw_attempts"], cfg["frames"]), "incomplete draws")
    camera = character["player_view"]
    first = cfg["view"] == "first"
    check(camera["body_visible"] is (not first) and
          exact(camera["viewmodel_frames"], cfg["frames"] if first else 0) and
          exact(camera["hidden_frames"], cfg["frames"] if first else 0) and
          (first or (type(camera["shoulder"]) in (int, float) and camera["shoulder"] == 1)), "unexpected viewpoint")
    check(isinstance(report.get("gpu"), str) and report["gpu"].strip(), "gpu")
    versions = report["gpu_versions"]
    check(all(type(versions[key]) is int and 0 <= versions[key] <= 0xffffffff
              for key in ("vendor", "device", "driver", "api")), "gpu_versions")
    refresh = report["monitor_refresh_hz"]
    check(type(refresh) in (float, int) and 0 < refresh < 1e6,
          "unknown refresh rate")
    check(report["present_mode"] in ("FIFO", "IMMEDIATE", "MAILBOX"), "presentation mode")
    graphics = dict(name=report["gpu"], versions=versions, refresh_hz=refresh)
    check(type(report["swapchain_builds"]) is int and report["swapchain_builds"] > 0, "swapchain builds")
    actual = {k: report[k] for k in ("simulation_hz", "present_mode", "swapchain_builds", "cull_mode",
                                      "ground_cull", "gpu_timestamp_scope")}
    actual["quality"] = quality(report)
    actual["travel"] = travel(report["player"], cfg)
    data["state_sha256"] = slot_state(slot.read_bytes(), cfg, hashes, rules, report["player"])
    return data, graphics, actual
