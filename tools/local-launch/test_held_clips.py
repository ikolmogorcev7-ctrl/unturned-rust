"""Synthetic tests for the local action importer. No private inputs required."""
import hashlib
import struct
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import held_clips as held


REST = (1., 2., 3., 0., 0., 0., 1., 1., 1., 1.)
ZERO = [0., 0., 0.]


def curve(a, b, start=0., end=2/60):
    return [start, end], {
        start: [a, ZERO, [6., 12., 18.]],
        end: [b, [12., 18., 24.], ZERO],
    }


class Curves(unittest.TestCase):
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
        clip = dict(ticks60=2, action="Use", fps=30, events=0, paths=[p for p, _, _ in held.joints()])
        with patch.object(held, "read_curves", return_value=tracks):
            data = held.pack([REST]*30, None, clip)
            self.assertEqual(data[:8], b"RIGACT01")
            self.assertEqual(struct.unpack_from("<IHHI", data, 40), (2, 24, 0, 48))
            self.assertEqual(len(data), 52 + 24*4 + 16*(52+40+40))
            tracks["Scale", clip["paths"][0]] = curve([1.]*3, ZERO)
            with self.assertRaises(ValueError):
                held.pack([REST]*30, None, clip)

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
            self.assertEqual(held.source(assets, record), path)
            for change in (dict(path="../test.anim"), dict(guid="b"*32), dict(sha256="0"*64)):
                with self.assertRaises(ValueError):
                    held.source(assets, record | change)


if __name__ == "__main__":
    unittest.main()
