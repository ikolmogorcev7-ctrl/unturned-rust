"""Synthetic tests for the local action importer. No private inputs required."""
import hashlib
import struct
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import bounded_input
import held_clips as held
import medical


REST = (1., 2., 3., 0., 0., 0., 1., 1., 1., 1.)
ZERO = [0., 0., 0.]


def curve(a, b, start=0., end=2/60):
    return [start, end], {
        start: [a, ZERO, [6., 12., 18.]],
        end: [b, [12., 18., 24.], ZERO],
    }


def clip_bytes(x):
    lines = ["  m_Legacy: 1", "  m_Name: Equip"]
    for kind, value in (("Rotation", (0, 0, 0, 1)), ("Position", (x, 2, 3)), ("Scale", (1, 1, 1))):
        lines.append(f"  m_{kind}Curves:")
        for joint, _, _ in held.joints():
            lines.append("  - curve:")
            for time in (0, 2/60):
                lines.append(f"        time: {time}")
                for label in ("value", "inSlope", "outSlope"):
                    axes = ", ".join(f"{k}: {v if label == 'value' else 0}"
                                     for k, v in zip("xyzw", value))
                    lines.append(f"        {label}: {{{axes}}}")
            lines.append(f"    path: {joint}")
    return ("\r\n".join(lines) + "\r\n").encode()


def asset(root, name, data, char):
    guid = char * 32
    (root/name).write_bytes(data)
    (root/(name + ".meta")).write_bytes(f"guid: {guid}\r\n".encode("utf-8-sig"))
    return dict(path=name, guid=guid, sha256=hashlib.sha256(data).hexdigest())


def equip(root, x):
    return dict(**asset(root, "equip.anim", clip_bytes(x), "a"), path_id="1", ticks60=2,
                action="Equip", fps=30, seconds=2/60, events=0, paths=[p for p, _, _ in held.joints()])


class Curves(unittest.TestCase):
    def test_replacing_clip_after_verification_cannot_change_packed_pose(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            first = equip(root, 1)
            verified = held.source(root, first)
            expected = held.pack([REST]*30, verified, first)
            second = equip(root, 5)
            changed = held.pack([REST]*30, held.source(root, second), second)
            self.assertNotEqual(expected, changed)
            self.assertEqual(expected, held.pack([REST]*30, verified, first))
            with self.assertRaises(ValueError):
                held.source(root, first)

    def test_padding_holds_endpoints_and_preserves_inner_tangents(self):
        value = curve([2., 4., 7.], [1., 2., 3.], 2/60, 4/60)
        keys = held.channel(value, REST, "Position", 6)
        self.assertEqual([k[0] for k in keys], [0, 2, 4, 6])
        self.assertEqual(keys[0][1:], [[1., 2., -4.], ZERO, ZERO])
        self.assertEqual(keys[3][1:], [ZERO]*3)
        self.assertEqual(keys[1][2], ZERO)
        self.assertEqual(keys[2][3], ZERO)
        self.assertAlmostEqual(keys[1][3][2], -0.3)
        self.assertAlmostEqual(keys[2][2][0], 0.2)

    def test_quaternion_derivatives_are_linear_and_keep_the_authored_sign(self):
        key = [[0., 0., 0., -1.], [0.]*4, [60., -120., 180., 240.]]
        keys = held.channel(([0., 2/60], {0.: key, 2/60: key}), REST, "Rotation", 2)
        self.assertEqual(keys[0][1], key[0])
        for actual, expected in zip(keys[0][3], [-1., 2., 3., 4.]):
            self.assertAlmostEqual(actual, expected, places=6)

    def test_bad_grid_and_excess_duration(self):
        for start, end in [(0., 1/60), (0., 4/60), (0., 0.0000001), (0., 0.032)]:
            with self.assertRaises(ValueError):
                held.channel(curve(ZERO, ZERO, start, end), REST, "Scale", 2)

    def test_binary_layout_and_only_hooks_accept_signed_scale(self):
        tracks = {}
        for path, _, hook in held.joints():
            rotation = [[0., 0., 0., 1.], [0.]*4, [0.]*4]
            tracks["Rotation", path] = ([0., 2/60], {0.: rotation, 2/60: rotation})
            tracks["Position", path] = curve(ZERO, ZERO)
            tracks["Scale", path] = curve([1.]*3, [-1. if hook else 1.]*3)
        clip = dict(path="use.anim", ticks60=2, action="Use", fps=30, events=0,
                    paths=[p for p, _, _ in held.joints()])
        with patch.object(held, "parse_curves", return_value=tracks):
            data = held.pack([REST]*30, b"", clip)
            self.assertEqual(data[:8], b"RIGACT01")
            self.assertEqual(struct.unpack_from("<IHHI", data, 40), (2, 24, 0, 48))
            self.assertEqual(len(data), 52 + 24*4 + 16*(52+40+40))
            tracks["Scale", clip["paths"][0]] = curve([1.]*3, ZERO)
            with self.assertRaises(ValueError):
                held.pack([REST]*30, b"", clip)

    def test_rejects_stale_or_redirected_sources(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            assets = root/"assets"
            assets.mkdir()
            path = assets/"test.anim"
            path.write_bytes(b"test")
            meta = assets/"test.anim.meta"
            meta.write_text("guid: " + "a"*32, encoding="utf-8")
            record = dict(path=path.name, guid="a"*32, sha256=hashlib.sha256(b"test").hexdigest())
            self.assertEqual(held.source(assets, record), b"test")
            for change in (dict(path="../test.anim"), dict(guid="b"*32), dict(sha256="0"*64)):
                with self.assertRaises(ValueError):
                    held.source(assets, record | change)


def rig(x):
    # Header, no source files and 30 nodes with two empty identity records each.
    node = bytes(2 * struct.calcsize("<IqiQ32s")) + struct.pack("<i10f", -1, x, *REST[1:])
    return b"UPOSCHR1" + bytes(140) + struct.pack("<II", 0, 30) + 30*node


class Kit(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.assets = self.root/"assets"
        self.assets.mkdir()
        self.kit = self.root/"kit"
        self.player = self.kit/"player"
        self.player.mkdir(parents=True)
        (self.kit/"ui").mkdir()
        (self.player/"positions.bin").write_bytes(rig(1))
        clip = equip(self.assets, 1)
        prefab = f"  m_Animations:\r\n  - {{fileID: 7400000, guid: {clip['guid']}, type: 2}}\r\n"
        item = dict(id=1, guid="e"*32,
                    animation_source=asset(self.assets, "Animations.prefab", prefab.encode(), "b"),
                    animations=dict(Equip=dict(clip, enabled=True, slot=0)),
                    held=dict(source="world", hook="RightHook", instance_name="sample"),
                    world=asset(self.assets, "Item.prefab", b"Model", "c"))
        self.catalog = dict(items=[item], clips={"1": clip})
        for name in ("inventory", "normal"):
            dest = self.kit/name
            model = dict(kind=1, hand=dict(joint=29), action="old")
            pin = medical.save(dest/"equipment.json", dict(models=[model]))
            medical.save(dest/"inventory.json", dict(equipment_sha256=pin, catalog=[]))
        self.bank()

    def bank(self, packed=False, size=2):
        data = b"{}".ljust(size)
        name = "anim_keep.bin" if packed else "anim_keep.json"
        (self.player/name).write_bytes(data)
        gesture = dict(id="keep", packed=packed, sha256=hashlib.sha256(data).hexdigest())
        bank = dict(actions=[dict(id="old")], cycles=[], gestures=[gesture])
        pin = medical.save(self.player/"animations.json", bank)
        medical.save(self.player/"preview.json",
                     dict(generation=held.GENERATION, animation_set_sha256=pin))
        return name

    def build(self, name):
        out = self.root/name
        with patch.object(held, "RIG_SHA256", hashlib.sha256(rig(1)).hexdigest()), \
                patch("builtins.print"):
            held.build(self.kit, self.assets, self.catalog, out)
        return {p.relative_to(out).as_posix(): p.read_bytes() for p in out.rglob("*") if p.is_file()}

    def test_verified_sources_survive_replacement_including_output_rig(self):
        expected = self.build("expected")
        swaps = {self.assets/"equip.anim": clip_bytes(9),
                 self.assets/"Animations.prefab": b"  m_Animations:\n",
                 self.player/"positions.bin": rig(9),
                 self.player/"animations.json": b"{}",
                 self.player/"anim_keep.json": b"[]"}
        for name in ("inventory", "normal"):
            swaps[self.kit/name/"equipment.json"] = b'{"models":[]}'
        check = bounded_input.checked

        def replace(path, expected, limit):
            data = check(path, expected, limit)
            if path in swaps:
                path.write_bytes(swaps.pop(path))
            return data

        with patch.object(bounded_input, "checked", replace):
            self.assertEqual(self.build("swapped"), expected)
        self.assertFalse(swaps)
        self.assertEqual(expected["player/positions.bin"], rig(1))
        self.assertEqual(expected["player/anim_keep.json"], b"{}")

    def test_missing_or_ambiguous_meta_guid_rejected(self):
        record = self.catalog["clips"]["1"]
        path = self.assets/"equip.anim.meta"
        for text in ("unrelated: sample", ("guid: " + record["guid"] + "\n") * 2):
            path.write_text(text, encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "GUID mismatch"):
                held.source(self.assets, record)

    def test_each_pinned_dependency_rejects_stale_bytes(self):
        for path in (self.player/"positions.bin", self.player/"animations.json",
                     self.kit/"inventory/equipment.json", self.kit/"normal/equipment.json",
                     self.assets/"Animations.prefab", self.assets/"Item.prefab"):
            with self.subTest(path=path):
                data = path.read_bytes()
                path.write_bytes(data + b" ")
                try:
                    with self.assertRaisesRegex(ValueError, "hash mismatch"):
                        self.build("bad-" + path.parent.name + path.name)
                finally:
                    path.write_bytes(data)

    def test_existing_medical_path_calls_match_parsers(self):
        path = self.assets/"equip.anim"
        self.assertEqual(medical.skeleton(self.player/"positions.bin"), [REST]*30)
        for full in (False, True):
            self.assertEqual(medical.read_curves(path, "Equip", full_path=full),
                             medical.parse_curves(held.unity_text(clip_bytes(1)), path,
                                                  "Equip", full_path=full))

    def test_overlay_limits_before_copy_or_open(self):
        original = Path.open
        for packed, limit in ((False, 68*1024), (True, 384*1024)):
            with self.subTest(packed=packed):
                name = self.bank(packed, limit)
                output = self.build(f"at-limit-{packed}")
                self.assertEqual(len(output["player/" + name]), limit)
                self.bank(packed, limit + 1)

                def guarded(path, *args, **kwargs):
                    if path == self.player/name:
                        self.fail("Opened oversized overlay")
                    return original(path, *args, **kwargs)

                dest = f"above-limit-{packed}"
                with patch.object(Path, "open", guarded):
                    with self.assertRaisesRegex(ValueError, name):
                        self.build(dest)
                self.assertFalse((self.root/dest/"player"/name).exists())

    def test_reject_stale_overlay_and_wrong_total(self):
        (self.player/"anim_keep.json").write_bytes(b"[]")
        with self.assertRaisesRegex(ValueError, "hash mismatch"):
            self.build("stale")
        self.bank()
        with patch.object(held, "OVERLAY_LIMIT", 2):
            with self.assertRaisesRegex(ValueError, "Total overlay"):
                self.build("too-large")


if __name__ == "__main__":
    unittest.main()
