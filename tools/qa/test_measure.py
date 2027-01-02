"""Exercise benchmark identity, ordering and refusal paths without a device."""
import copy
import json
import sys
from pathlib import Path
import platform
import tempfile
import unittest
from unittest.mock import patch

import measure
import profile_build as source
import profile_window as window


def archive(root, revision, binary=b"sample", suite="host"):
    root.mkdir()
    build = dict(profile=dict(opt_level="3", test=False, debug_assertions=False),
                 features=[], rustc="rustc 1.88\nhost: test-target", target="test-target",
                 contract=dict(lto="thin", codegen_units=1, profile_sha256="a"*64, config_sha256="b"*64),
                 system=platform.system(), arch=platform.machine())
    manifest = dict(schema=1, suite=suite, revision=revision * 64, lock_sha256="c" * 64,
                    binary_sha256=source.digest(binary), build=build)
    source.put(root / "build.json", manifest)
    (root / source.executable(suite)).write_bytes(binary)
    return manifest


def sample():
    return dict(metrics=dict(tick_mean_ms=0.1, tick_p99_ms=0.2, region_mean_ms=0.05,
                             region_p99_ms=0.15, load_ms=9.0, peak_working_set_bytes=1024),
                samples=dict(ticks=1024, regions=1024), state_sha256="b" * 64)


def slot_bytes(session):
    body = json.dumps(session, separators=(",", ":"), allow_nan=False).encode()
    return b'{"session":' + body + b',"sha256":"' + source.digest(body).encode() + b'"}'


class PairedProbes(unittest.TestCase):
    def test_shared_cargo_home_is_independent_of_checkout_depth(self):
        home = self.root / "shared"
        home.mkdir()
        config = home / "config.toml"
        config.write_text('[net]\noffline=true', encoding="utf-8")
        env = dict(CARGO_HOME=str(home))
        roots = [self.root / "one", self.root / "deep" / "two" / "checkout"]
        for root in roots:
            root.mkdir(parents=True)
            (root / "Cargo.toml").write_text('[profile.release]\nlto="thin"\ncodegen-units=1\n',
                                               encoding="utf-8")
        a, b = [source.compiler_contract(root, env) for root in roots]
        self.assertEqual(a, b)
        config.write_text('[net]\noffline=false', encoding="utf-8")
        self.assertNotEqual(a, source.compiler_contract(roots[1], env))

    def test_compiler_identity_uses_the_cargo_checkout(self):
        with patch.object(source.subprocess, "check_output", return_value="rustc 1.88\nhost: abc") as call:
            self.assertEqual(source.compiler_version(), "rustc 1.88\nhost: abc")
            call.assert_called_once_with(["rustc", "-Vv"], cwd=source.ROOT, text=True)

    def test_external_profile_and_target_overrides_are_not_the_same_build(self):
        manifest = self.root / "Cargo.toml"
        manifest.write_text('[profile.release]\nlto="thin"\ncodegen-units=1\n', encoding="utf-8")
        env = dict(CARGO_HOME=str(self.root / "cargo"))
        clean = source.compiler_contract(self.root, env)
        for key, value in (("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "16"),
                           ("CARGO_PROFILE_RELEASE_LTO", "off"),
                           ("CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS", "-C opt-level=1"),
                           ("CARGO_BUILD_TARGET", "other"), ("CARGO_ENCODED_RUSTFLAGS", "-g"),
                           ("RUSTFLAGS", "-g"), ("CARGO_INCREMENTAL", "1")):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, key):
                source.compiler_contract(self.root, dict(env, **{key: value}))
        config = self.root / ".cargo" / "config.toml"
        config.parent.mkdir()
        config.write_text('[build]\nrustflags=["-g"]', encoding="utf-8")
        changed = source.compiler_contract(self.root, env)
        self.assertNotEqual(clean["config_sha256"], changed["config_sha256"])
        path = self.paths["candidate"] / "build.json"
        desc = source.strict(path.read_bytes())
        desc["build"]["contract"]["config_sha256"] = "c" * 64
        path.write_text(json.dumps(desc), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "toolchains differ"):
            self.run_pair(None)
        manifest.write_text('[profile.release]\nlto="off"\ncodegen-units=16\n', encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "thin LTO"):
            source.compiler_contract(self.root, env)

    def test_release_targets_are_scoped_by_revision(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            env = dict(CARGO_TARGET_DIR=str(root))
            a = source.target_directory("a" * 64, env)
            b = source.target_directory("b" * 64, env)
            self.assertNotEqual(a, b)
            self.assertTrue(all(path.is_relative_to(root) for path in (a, b)))
            for revision, options in (("x", env), ("a" * 64, {}),
                                      ("a" * 64, dict(CARGO_TARGET_DIR="relative")),
                                      ("a" * 64, dict(CARGO_TARGET_DIR=str(source.ROOT)))):
                with self.assertRaises(ValueError):
                    source.target_directory(revision, options)

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.paths = {key: self.root / key for key in measure.LABELS}
        for key in measure.LABELS:
            archive(self.paths[key], "1" if key == "base" else "2", binary=key.encode())
        self.out = self.root / "archive"

    def run_pair(self, one):
        with patch.object(measure, "observation", side_effect=one), \
                patch.object(source, "platform_info", return_value={"cpu": "test"}):
            return measure.pair("host", "seam", self.paths, self.out, 5, 2)

    def test_invalid_schedule_is_rejected_before_launch(self):
        for count, workers in ((4, 1), (32, 1), (5.0, 1), (5, 65), (5, True), (5, 0)):
            with self.subTest(count=count, workers=workers), self.assertRaisesRegex(ValueError, "worker count"):
                measure.pair("host", "walk", self.paths, self.out, count, workers)
            self.assertFalse(self.out.exists())

    def test_exact_order_prime_excluded_and_raw_artifacts_retained(self):
        order = []

        def observe(suite, scenario, root, inputs, hashes, cfg, executable):
            order.append(executable.parent.name)
            root.mkdir()
            source.put(root / "report.json", dict(example=True))
            data = sample()
            if len(order) <= 2:
                data["metrics"]["load_ms"] = 100
            return data, {}, {}

        result = self.run_pair(observe)
        self.assertEqual(order, ["candidate", "base", "base", "candidate"] * 3)
        self.assertEqual(len(list(self.out.glob("*/report.json"))), 12)
        self.assertEqual(result["regressions"], [])
        self.assertEqual(result["rounds"], 5)
        for label in measure.LABELS:
            log = source.strict((self.out / (label + ".json")).read_bytes())
            self.assertEqual([x["round"] for x in log["runs"]], list(range(1, 6)))
            self.assertEqual([x["metrics"]["load_ms"] for x in log["runs"]], [9] * 5)
        with self.assertRaises(FileExistsError):
            self.run_pair(observe)

    def test_incomplete_or_changed_measurements_cannot_pass(self):
        for field in ("hardware", "settings", "state_sha256", "samples", "binary", "inputs"):
            with self.subTest(field=field):
                self.out = self.root / field

                def observe(*args):
                    current = sample()
                    device, actual = {}, {}
                    if args[2].name == "05-candidate":
                        if field == "hardware":
                            device["driver"] = "changed"
                        elif field == "settings":
                            actual["swapchain"] = 3
                        elif field == "state_sha256":
                            current[field] = "f" * 64
                        elif field == "samples":
                            current[field]["ticks"] -= 1
                        elif field == "binary":
                            args[-1].write_bytes(b"changed")
                        else:
                            (args[3] / "rules.json").write_bytes(b"changed")
                    return current, device, actual

                with self.assertRaises(ValueError):
                    self.run_pair(observe)
                self.assertFalse((self.out / "comparison.json").exists())
                if field == "binary":
                    (self.paths["candidate"] / source.executable("host")).write_bytes(b"candidate")

    def test_regression_detected_without_a_different_final_state(self):
        def observe(*args):
            data = sample()
            if args[-1].parent.name == "candidate":
                data["metrics"]["tick_p99_ms"] = 0.4
            return data, {}, {}

        result = self.run_pair(observe)
        self.assertEqual(result["regressions"], ["tick_p99_ms"])
        self.assertEqual(source.strict((self.out / "comparison.json").read_bytes()), result)

    def test_invalid_archive_or_changed_build_profile(self):
        path = self.paths["candidate"] / "build.json"
        original = path.read_bytes()
        for data in (b'{"schema":1,"schema":1}', b'{"v":NaN}', b'{"v":1e9999}'):
            with self.assertRaises(ValueError):
                source.strict(data)
        for field, value in (("revision", "bad"), ("suite", "client"), ("build", {}),
                             ("schema", True), ("binary_sha256", "2" * 64)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                path.write_bytes(json.dumps({**json.loads(original), field: value}).encode())
                source.inspect("host", self.paths["candidate"])
        altered = json.loads(original)
        altered["build"]["rustc"] = "other\nhost: test-target"
        path.write_bytes(json.dumps(altered).encode())
        with self.assertRaisesRegex(ValueError, "toolchains differ"):
            self.run_pair(None)
        altered["build"]["profile"]["debug_assertions"] = True
        path.write_bytes(json.dumps(altered).encode())
        with self.assertRaisesRegex(ValueError, "release profile"):
            source.inspect("host", self.paths["candidate"])

    def test_slot_checks_the_exact_body_and_bound_inputs(self):
        hashes = {key: "10" * 32 for key in ("inventory", "rules", "scene", "preview", "theme")}
        cfg = window.settings("first", 2, 1024)
        sha = list(bytes.fromhex(hashes["preview"]))
        rules = dict(items=[dict(id=11, kind=13)], spawns=[dict(kind=15)],
                     nearby=dict(page=8), shortcuts=[11])
        player = dict(ticks=1054, scripted=True, position=[0, 0, 0],
                      velocity=[0, 0, 0], grounded=True)
        kit = dict(items=[dict(id=11, kind=13, place=dict(page=2))],
                   distant=[dict(id=12, kind=15, place=dict(page=8))],
                   next_id=13, in_hand=11, quick=dict(selected=11))
        dynamics = dict(active=[], sleeping=[dict(id=12)], pending=[])
        session = dict(schema=4, content=dict(inventory=sha, rules=sha, scene=sha),
                       state=dict(world=dict(tick=1054), player=player.copy(), kit=kit, physics=dynamics,
                                  life={}, gestures={}, buttons={}, cursor=12, recent=[], changed_id=None, ack=None),
                       view=dict(loot_seed=42, third_person=False,
                                 left_shoulder=False, motion={"preview": sha}))
        slot = slot_bytes(session)
        self.assertEqual(window.slot_state(slot, cfg, hashes, rules, player), json.loads(slot)["sha256"])
        with self.assertRaises(ValueError):
            window.slot_state(slot.replace(b'"tick":1054', b'"tick":1055'), cfg, hashes, rules, player)
        for key in ("inventory", "scene", "preview", "rules"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                window.slot_state(slot, cfg, {**hashes, key:"ff"*32}, rules, player)
        for item, key, value in ((kit, "in_hand", 12), (kit, "next_id", 202),
                                 (kit["distant"][0], "kind", 13), (kit["items"][0], "id", 12),
                                 (dynamics, "active", [dict(id=12)]), (dynamics, "sleeping", []),
                                 (session["state"]["player"], "position", [1, 0, 0]),
                                 (session["view"], "loot_seed", 0), (session["view"], "third_person", 0),
                                 (session["state"]["world"], "tick", False), (session, "schema", 3)):
            original = item[key]
            item[key] = value
            with self.assertRaises(ValueError):
                window.slot_state(slot_bytes(session), cfg, hashes, rules, player)
            item[key] = original

        # A simultaneous change of ownership and removal of the matching
        # body cannot be detected from the final two collections alone.
        for authored in (False, True):
            initial = copy.deepcopy(rules)
            if authored:
                initial["spawns"].clear()
                initial["items"].append(copy.deepcopy(kit["distant"][0]))
            visible = copy.deepcopy(session)
            bag = visible["state"]["kit"]
            bag["items"].append(bag["distant"].pop())
            self.assertTrue(window.slot_state(slot_bytes(visible), cfg, hashes, initial, player))
            bag["items"][-1]["place"]["page"] = 2
            visible["state"]["physics"]["sleeping"].clear()
            with self.subTest(authored=authored), self.assertRaisesRegex(ValueError, "ground ownership"):
                window.slot_state(slot_bytes(visible), cfg, hashes, initial, player)

        for key, value in (("position", [True, False, True]), ("velocity", []),
                           ("velocity", [0, "0", 0]), ("grounded", None)):
            # An invalid vector repeated in both places is still invalid.
            changed = copy.deepcopy(session)
            changed["state"]["player"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                window.slot_state(slot_bytes(changed), cfg, hashes, rules, {**player, key: value})
        for key in ("life", "gestures", "buttons", "player", "kit", "physics", "recent", "cursor"):
            changed = copy.deepcopy(session)
            changed["state"][key] = False
            with self.subTest(key=key), self.assertRaises(ValueError):
                window.slot_state(slot_bytes(changed), cfg, hashes, rules, player)

    def test_late_process_failure_cannot_publish_an_observation(self):
        failed = self.root / "failed"
        failed.mkdir()
        # A report can already be visible when Vulkan shutdown or the save fails.
        command = [sys.executable, "-B", "-c", "print('{}'); raise SystemExit(1)"]
        with self.assertRaisesRegex(ValueError, "exited with 1"):
            measure.run(command, failed)
        self.assertEqual(source.strict((failed / "report.json").read_bytes()), {})
        with self.assertRaises(FileExistsError):
            measure.run(command, failed)

    def test_observed_quality_excludes_the_cost_of_rendering(self):
        report = {"scene": {"map": "demo", "terrain_dimensions": [65, 65]},
                  "texture_upload": dict(side=512, layers=7, mip_levels=10, anisotropy=8),
                  "cull_mode": "BACK", "ground_cull": "NONE",
                  "character_world": {"frame_policy": "feet", "pose_policy": "test",
                                      "player_view": dict(near=0.08, vertical_fov_degrees=100),
                                      "surface": dict(sampling="nearest")}}
        expected = window.quality(report)
        for key in ("scene", "texture_upload", "character_world"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                window.quality({**report, key: None})
        for path, changed in (("texture_upload.side", 1024), ("texture_upload.layers", 6),
                              ("texture_upload.mip_levels", 4), ("texture_upload.anisotropy", 1),
                              ("character_world.player_view.vertical_fov_degrees", 80),
                              ("character_world.player_view.near", 0.1)):
            copy_of = copy.deepcopy(report)
            part = copy_of
            for key in path.split(".")[:-1]:
                part = part[key]
            key = path.split(".")[-1]
            part[key] = changed
            self.assertNotEqual(window.quality(copy_of), expected)
            for invalid in (False, None, 0, float("inf")):
                part[key] = invalid
                with self.assertRaises(ValueError):
                    window.quality(copy_of)
        report["texture_upload"]["upload_bytes"] = 100
        report["character_world"]["draws"] = 20
        self.assertEqual(window.quality(report), expected)
        report["character_world"]["surface"]["sampling"] = "linear"
        self.assertNotEqual(window.quality(report), expected)

    def test_short_run_and_sustained_walk_require_the_actual_motion(self):
        for camera in ("first", "third"):
            short = window.settings(camera, 2, 1024)
            walking = window.settings(camera + "-walk", 2, 1024)
            for cfg, driven, distance, total, moved, stopped in (
                    (short, 60, 7.0, 10.12, 60, 964), (walking, 1024, 76.79, 78.9, 1024, 0)):
                travel = dict(driven_ticks=driven, sprint_ticks=driven if cfg["sprint"] else 0,
                              moved_ticks=moved, distance_m=distance, longest_stop=stopped,
                              backward_ticks=512 if cfg is walking else 0,
                              reversals=16 if cfg is walking else 0,
                              first_reversal_tick=65 if cfg is walking else None,
                              last_reversal_tick=1025 if cfg is walking else None,
                              first_jump_tick=cfg["jump_tick"])
                player = dict(scripted_travel=travel, jumps_started=int(cfg["sprint"]),
                              horizontal_distance=total, horizontal_stall_ticks=0,
                              maximum_horizontal_stall_ticks=0)
                self.assertEqual(window.travel(player, cfg)["driven_ticks"], driven)
                for key, value in (("moved_ticks", 0), ("driven_ticks", True),
                                   ("distance_m", 0.1), ("sprint_ticks", 7),
                                   ("first_jump_tick", 30), ("longest_stop", 8),
                                   ("backward_ticks", 513), ("reversals", 32),
                                   ("first_reversal_tick", 33), ("last_reversal_tick", 1024)):
                    with self.subTest(camera=camera, key=key), self.assertRaises(ValueError):
                        window.travel({**player, "scripted_travel": {**travel, key: value}}, cfg)
                delta = -1 if cfg is walking else 1
                shifted = dict(travel, moved_ticks=moved + delta, longest_stop=stopped - delta)
                with self.assertRaisesRegex(ValueError, "movement counts"):
                    window.travel({**player, "scripted_travel": shifted}, cfg)
                with self.assertRaises(ValueError):
                    window.travel({**player, "horizontal_stall_ticks": 40,
                                   "maximum_horizontal_stall_ticks": 40}, cfg)
                with self.assertRaises(ValueError):
                    window.travel(player, short if cfg is walking else walking)

    def test_character_measurement_does_not_request_readback(self):
        cfg = window.settings("third", 2, 1024)
        keys = ("inventory", "scene", "preview", "rules", "theme")
        args = window.command("game", cfg, {key: self.root / key for key in keys},
                              dict.fromkeys(keys, "a" * 64), self.root / "scene.slot")
        for required in ("--save", "--character-live", "--player-smoke", "--gpu-timing"):
            self.assertIn(required, args)
        self.assertFalse({"--capture", "--character-png", "--report", "--load"}.intersection(args))
        self.assertEqual(args[args.index("--frames") + 1], "1054")
        self.assertEqual(args[args.index("--player-view") + 1], "right")
        self.assertEqual(args[args.index("--smoke-move-ticks") + 1], "90")
        self.assertNotIn("--smoke-walk", args)
        cfg = window.settings("third-walk", 2, 1024)
        args = window.command("game", cfg, {key: self.root / key for key in keys},
                              dict.fromkeys(keys, "a" * 64), self.root / "walk.slot")
        self.assertEqual(args[args.index("--smoke-move-ticks") + 1], "1054")
        self.assertIn("--smoke-walk", args)
        self.assertEqual(args[args.index("--smoke-shuttle-ticks") + 1], "64")
