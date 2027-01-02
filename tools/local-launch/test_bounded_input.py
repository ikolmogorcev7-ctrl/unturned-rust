"""The builders must agree on byte limits and reject unstable inputs."""
import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import bounded_input
import gameplay_rules
import item_audio
import item_world


class BoundedInput(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.file = self.root / "sample"
        self.data = b"abcd"
        self.pin = hashlib.sha256(self.data).hexdigest()
        self.file.write_bytes(self.data)

    def test_limit_digest_and_existing_signatures(self):
        for check in (item_audio.checked, item_world.checked, gameplay_rules.verified):
            with self.subTest(check=check):
                self.assertEqual(check(self.file, self.pin, 4), self.data)
                with self.assertRaisesRegex(ValueError, "hash mismatch"):
                    check(self.file, "0" * 64, 4)
                with patch.object(Path, "open", side_effect=AssertionError("oversized read")):
                    with self.assertRaisesRegex(ValueError, "sample"):
                        check(self.file, self.pin, 3)
        self.assertEqual(item_world.checked(self.file, digest=self.pin, limit=4), self.data)
        self.assertEqual(item_audio.checked(self.file, expected=self.pin, limit=4), self.data)
        self.assertEqual(gameplay_rules.verified(self.file, pin=self.pin), self.data)

    def test_empty_and_non_regular_inputs(self):
        self.file.write_bytes(b"")
        for path in (self.file, self.root):
            with self.assertRaisesRegex(ValueError, "scene"):
                bounded_input.read_limited(path, 4, "scene")

    def test_short_read_and_extra_byte(self):
        for result in ([b"abc"], [self.data, b"!"]):
            with self.subTest(result=result), self.file.open("rb") as stream:
                with patch.object(Path, "open", return_value=stream), \
                        patch.object(stream, "read", side_effect=result):
                    with self.assertRaisesRegex(ValueError, "changed length"):
                        bounded_input.read_limited(self.file, 4, "scene")

    def test_replaced_path_even_when_size_and_digest_match(self):
        other = self.root / "other"
        other.write_bytes(self.data)
        with patch.object(Path, "stat", side_effect=[self.file.stat(), other.stat()]):
            with self.assertRaisesRegex(ValueError, "changed during read"):
                bounded_input.checked(self.file, self.pin, 4)

    def test_profile_build_checks_each_input_before_parsing(self):
        bank = gameplay_rules.encoded(dict(actions=[]))
        models = gameplay_rules.encoded(dict(models=[]))
        ground = gameplay_rules.encoded(dict(colliders=[], shapes=[]))
        profile = gameplay_rules.encoded(dict(
            catalog=[], hands={}, nearby={}, items=[],
            equipment_sha256=gameplay_rules.digest(models),
            ground_sha256=gameplay_rules.digest(ground)))
        preview = gameplay_rules.encoded(dict(animation_set_sha256=gameplay_rules.digest(bank)))
        # Each valid file lets build advance to the next empty input. Even the
        # scene limit can be checked without allocating a scene-sized file.
        for name, limit, data in [
            ("inventory", 16 * 1024**2, profile), ("preview", 4096, preview),
            ("animations", 32 * 1024, bank), ("equipment", 1024**2, models),
            ("ground", 4 * 1024**2, ground), ("scene", 128 * 1024**2, b"")
        ]:
            with self.subTest(name=name):
                path = self.root / (name + ".json")
                path.write_bytes(b"")
                with self.assertRaisesRegex(ValueError, rf"{name}\.json.*1\.\.{limit} bytes"):
                    gameplay_rules.build(self.root / "inventory.json", self.root,
                                         self.root / "scene.json")
                path.write_bytes(data)

    def test_clip_limits_are_distinct_and_checked_before_parsing(self):
        for packed, ext, limit in [(True, "bin", 384 * 1024), (False, "json", 68 * 1024)]:
            with self.subTest(packed=packed):
                path = self.root / ("anim_Equip." + ext)
                payload = (b"RIGACT01" + bytes(32) + (30).to_bytes(4, "little")
                           if packed else b'{"duration_ticks":30}')
                for length in (limit, limit + 1):
                    raw = payload.ljust(length)
                    path.write_bytes(raw)
                    clips = {"Equip": dict(packed=packed, sha256=gameplay_rules.digest(raw))}
                    if length == limit:
                        self.assertEqual(gameplay_rules.duration(self.root, clips, "Equip"), 30)
                    else:
                        with self.assertRaisesRegex(ValueError, "anim_Equip"):
                            gameplay_rules.duration(self.root, clips, "Equip")
