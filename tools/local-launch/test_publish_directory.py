"""Synthetic late failures and retries, without game inputs."""
import hashlib
import io
import os
from contextlib import redirect_stdout
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import held_clips
import item_audio
import medical
from publish_directory import publish_directory, publish_files
from test_held_clips import clip_bytes, rig


def medical_inputs(root, gestures=0):
    player = root/"kit/player"
    player.mkdir(parents=True, exist_ok=True)
    (player/"positions.bin").write_bytes(rig(1))
    medical.save(player/"preview.json", {"generation": "fixture"})
    medical.save(player/"animations.json", dict(actions=[], gestures=[{}]*gestures))
    item = dict(name="Test", definition=dict(id=7, size=[1, 1]), details=dict(usable=True))
    for mode in ("inventory", "normal"):
        medical.save(root/"kit"/mode/"inventory.json", dict(catalog=[item]))
    dat, prefab, clip = root/"Test.dat", root/"Animations.prefab", root/"Use.anim"
    dat.write_text("ID 7\nType Medical\nUseable Consumeable\nSize_X 1\nSize_Y 1\n")
    (root/"English.dat").write_text("Name Test\nDescription Example\n")
    guid = "a"*32
    prefab.write_text(f"guid: {guid},")
    (root/"Use.anim.meta").write_text(f"guid: {guid}")
    # medical expects 17 joints x 3 channels. Only the eight arm joints are packed.
    joints = list(held_clips.joints()) + [(f"Extra{i}", i, False) for i in range(9)]
    with patch.object(held_clips, "joints", return_value=joints):
        clip.write_bytes(clip_bytes(1).replace(b"m_Name: Equip", b"m_Name: Use"))
    return ["--kit", str(player.parent), "--bind", str(dat), str(prefab), str(clip)]


def audio_inputs(root):
    compact = root/"compact"
    compact.mkdir()
    pcm = bytes(4)
    (compact/"interactions.pcm").write_bytes(pcm)
    pin = hashlib.sha256(pcm).hexdigest()
    item = dict(kind=1, inventory=0, equip=None, wear=None, use=None)
    manifest = medical.save(compact/"interactions.json",
                            dict(items=[item], fracture=1, schema=1, pcm_sha256=pin))
    calls = {key: dict(definition=None) for key in ("Wear", "Use", "Equip", "Refill", "Aid")}
    calls.update(Inventory=dict(definition=0), World=dict(definition=0))
    events = dict(items=[dict(id=1, events=calls)], fracture=dict(definition=1),
                  compact=dict(manifest_sha256=manifest, pcm_sha256=pin))
    return medical.save(root/"events.json", events)


def snapshot(root):
    return {p.relative_to(root): p.read_bytes() for p in root.rglob("*") if p.is_file()}


class Publication(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.target = self.root/"out"

    def test_medical_late_overlay_limit_allows_retry(self):
        def run(args, target):
            with patch.object(sys, "argv", ["medical.py", *args, "--output", str(target)]):
                with redirect_stdout(io.StringIO()) as log:
                    medical.main()
            return log.getvalue()

        args = medical_inputs(self.root, gestures=32)
        before = set(self.root.iterdir())
        with patch.object(medical, "save", wraps=medical.save) as save:
            with self.assertRaisesRegex(ValueError, "Too many overlay clips"):
                run(args, self.target)
        self.assertEqual([call.args[0].name for call in save.call_args_list], ["anim_use_7.json"])
        self.assertEqual(set(self.root.iterdir()), before)
        args = medical_inputs(self.root)
        reference = self.root/"reference"
        self.assertEqual(run(args, self.target), run(args, reference))
        self.assertEqual(snapshot(self.target), snapshot(reference))
        self.assertTrue((self.target/"player/anim_use_7.json").is_file())

    def test_second_write_fails_after_first_file_then_retries(self):
        pin = audio_inputs(self.root)
        original = Path.write_bytes
        calls = []

        def write(path, data):
            calls.append(path.name)
            if len(calls) == 2:
                original(path, data[:1])
                raise OSError("second write")
            return original(path, data)

        before = set(self.root.iterdir())
        with patch.object(Path, "write_bytes", write):
            with self.assertRaisesRegex(OSError, "second write"):
                item_audio.build(self.root, pin, self.target)
        self.assertEqual(calls, ["interactions.pcm", "interactions.json"])
        self.assertEqual(set(self.root.iterdir()), before)
        reference = self.root/"reference"
        self.assertEqual(item_audio.build(self.root, pin, self.target),
                         item_audio.build(self.root, pin, reference))
        self.assertEqual(snapshot(self.target), snapshot(reference))

    def test_existing_output_even_if_empty_is_never_used_for_staging(self):
        for kind in ("empty", "directory", "file"):
            with self.subTest(kind=kind):
                target = self.root/kind
                if kind == "file":
                    target.write_bytes(b"existing")
                else:
                    target.mkdir()
                    if kind == "directory":
                        (target/"other").write_bytes(b"existing")
                before = snapshot(self.root)
                identity = target.stat()
                with self.assertRaises(FileExistsError):
                    with publish_directory(target):
                        self.fail("Opened an existing output")
                self.assertTrue(os.path.samestat(target.stat(), identity))
                self.assertEqual(snapshot(self.root), before)

    def test_conflict_after_last_write_preserves_even_empty_directory(self):
        for kind in ("empty", "directory", "file"):
            with self.subTest(kind=kind):
                target = self.root/kind
                before = set(self.root.iterdir())
                with self.assertRaises((FileExistsError, PermissionError)):
                    with publish_directory(target) as stage:
                        (stage/"ours").write_bytes(b"ready")
                        self.assertFalse(target.exists())
                        if kind == "file":
                            target.write_bytes(b"theirs")
                        else:
                            target.mkdir()
                            if kind == "directory":
                                (target/"other").write_bytes(b"theirs")
                        identity = target.stat()
                self.assertEqual(set(self.root.iterdir()), before | {target})
                self.assertTrue(os.path.samestat(target.stat(), identity))
                if kind == "file":
                    self.assertEqual(target.read_bytes(), b"theirs")
                else:
                    expected = {} if kind == "empty" else {Path("other"): b"theirs"}
                    self.assertEqual(snapshot(target), expected)

    def test_first_complete_publisher_wins(self):
        with self.assertRaises((FileExistsError, PermissionError)):
            with publish_directory(self.target) as stage:
                (stage/"a").write_bytes(b"pending")
                publish_files(self.target, {"a": b"winner", "b": b"second"})
        self.assertEqual(snapshot(self.root), {Path("out/a"): b"winner", Path("out/b"): b"second"})
        self.assertEqual(list(self.root.iterdir()), [self.target])

    def test_short_write_and_interruption_clean_up_only_private_data(self):
        keep = self.root/".profile-foreign"
        keep.mkdir()
        with patch.object(Path, "write_bytes", return_value=1):
            with self.assertRaisesRegex(OSError, "Incomplete profile write"):
                publish_files(self.target, {"partial": b"two"})
        with self.assertRaises(KeyboardInterrupt):
            with publish_directory(self.target) as stage:
                (stage/"incomplete").write_bytes(b"partial")
                raise KeyboardInterrupt
        self.assertEqual(list(self.root.iterdir()), [keep])

    def test_rules_file_partial_write_and_conflict_at_publish(self):
        from publish_directory import publish_file
        write = Path.write_bytes

        def fail(path, data):
            write(path, data[:1])
            raise OSError("no space")

        with patch.object(Path, "write_bytes", fail), self.assertRaises(OSError):
            publish_file(self.target, b"rules")
        self.assertEqual(list(self.root.iterdir()), [])
        publish_file(self.target, b"rules")
        self.assertEqual(self.target.read_bytes(), b"rules")
        late = self.root/"late"

        def conflict(path, data):
            write(late, b"winner")
            return write(path, data)

        with patch.object(Path, "write_bytes", conflict), self.assertRaises(OSError):
            publish_file(late, b"loser")
        self.assertEqual(late.read_bytes(), b"winner")

    def test_dangling_output_link_is_not_followed(self):
        dest = self.root/"not-created"
        try:
            self.target.symlink_to(dest, target_is_directory=True)
        except (NotImplementedError, OSError):
            self.skipTest("directory symlinks unavailable")
        with self.assertRaises(FileExistsError):
            publish_files(self.target, {"data": b"test"})
        self.assertTrue(self.target.is_symlink())
        self.assertFalse(dest.exists())

    def test_parent_policy_and_flat_filenames(self):
        nested = self.target/"nested"
        with self.assertRaises(FileNotFoundError):
            publish_files(nested, {"info": b"x"}, parents=False)
        self.assertFalse(self.target.exists())
        with self.assertRaises(ValueError):
            publish_files(self.target, {"../../escaped": b"x"})
        self.assertEqual(list(self.root.iterdir()), [])
        publish_files(nested, {"info": b"ok"})
        self.assertEqual(snapshot(self.target), {Path("nested/info"): b"ok"})


if __name__ == "__main__":
    unittest.main()
