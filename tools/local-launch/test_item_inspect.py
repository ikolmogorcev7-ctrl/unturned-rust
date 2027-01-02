"""Synthetic fixtures only. Run with python -B tools/local-launch/test_item_inspect.py."""
import hashlib
import pathlib
import tempfile
import unittest

from item_inspect import bind, encode, prepare


def pin(path, obj):
    data = encode(obj)
    path.write_bytes(data)
    return hashlib.sha256(data).hexdigest()


class Inspect(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = pathlib.Path(tmp.name)
        self.folder = self.base / "held"
        (self.folder / "models").mkdir(parents=True)
        guid = "c" * 32
        file = f"models/{guid}.json"
        socket = dict(joint=27, offset=[0]*3, rotation=[0, 0, 0, 1])
        root = dict(t=[0]*3, r=[0, 0, 1, 0], s=[1]*3)
        meta = dict(file=file, sha256=pin(self.folder / file, dict(nodes=[root])))
        self.bank = dict(models={guid: meta}, items=[dict(
            id=73, guid="a"*32, model=guid, instance_name="42",
            actions=[dict(name="Use", bindings=[0]), dict(name="Equip", bindings=[1])])])
        self.gear = dict(schema=4, held_sha256=pin(self.folder / "held.json", self.bank), models=[
            dict(kind=42, hand=socket, stow=[None, socket]),
            dict(kind=73, hand=socket, stow=[None, None], parts=dict(guid="a"*32))])
        shape = dict(socket, scale=[1]*3, name="42", center=[0, .1, 0], size=[.4, .2, .5],
                     layer=13, tag="Item", trigger=False, use_parts_root=False)
        self.data = dict(
            schema=1, units="native_m_full_size", quaternion="xyzw", distance=8, mask=0x2600,
            triggers=True, wear=[dict(shape, layer=10, tag="Enemy", kind=63)],
            body=[dict(shape, layer=9, tag="Player", trigger=True, action=action, joint=i)
                  for i, action in enumerate(["Shirt"]*3+["Pants"]*2+[None])],
            active=[dict(shape, kind=73, prefab_guid=guid, guid="a"*32, rotation=root["r"],
                         use_parts_root=True, root_tracks=["Use"]),
                    dict(shape, kind=42, center=[0]*3)],
            stow=[dict(shape, kind=42, page=1)])
        self.profile = {"catalog": [{"definition": {"id": k}} for k in (42, 63, 73)]}

    def test_pins_preserve_the_input_and_do_not_join_by_name(self):
        self.profile["equipment_sha256"] = pin(self.base / "equipment.json", self.gear)
        pin(self.base / "inventory.json", self.profile)
        path = self.base / "inspect.json"
        digest = pin(path, self.data)
        inputs = {p: p.read_bytes() for p in self.base.rglob("*.json")}
        outputs = prepare(self.base, path, digest)
        self.assertEqual(prepare(self.base, path, digest), outputs)
        self.assertTrue(all(p.read_bytes() == v for p, v in inputs.items()))
        bind(self.folder, self.profile, self.gear, self.data)
        self.assertEqual(encode(self.gear), outputs["equipment.json"])
        static, moving = self.gear["models"]
        self.assertEqual(static["inspect"]["hand"]["center"], [0]*3)
        self.assertEqual(static["inspect"]["stowed"]["center"], [0, .1, 0])
        self.assertEqual(moving["inspect"]["hand"]["center"], [0, .1, 0])
        self.assertNotIn("stowed", moving["inspect"])
        self.assertEqual(self.gear["inspect"][5]["target"], "Block")
        self.profile["equipment_sha256"] = hashlib.sha256(encode(self.gear)).hexdigest()
        self.assertEqual(encode(self.profile), outputs["inventory.json"])
        path.write_bytes(b"{}")
        with self.assertRaises(ValueError):
            prepare(self.base, path, digest)

    def test_reject_incomplete_or_substituted_bindings(self):
        from copy import deepcopy
        for change in (
            lambda d: d["body"].pop(),
            lambda d: d["body"][0].update(action="Pants"),
            lambda d: d["body"][2].update(trigger=False),
            lambda d: d["wear"][0].update(size=[1, 0, 1]),
            lambda d: d["wear"][0].update(center=[1, float("nan"), 1]),
            lambda d: d["active"].pop(),
            lambda d: d["active"][0].update(root_tracks=["Equip"]),
            lambda d: d["active"][0].update(rotation=[0, 0, 0, 1]),
            lambda d: d["active"][0].update(prefab_guid="d"*32),
            lambda d: d["active"][0].update(use_parts_root=False),
            lambda d: d["stow"][0].update(page=0),
            lambda d: d["stow"][0].update(joint=2),
            lambda d: d["stow"].clear(),
        ):
            data = deepcopy(self.data)
            change(data)
            with self.assertRaises(ValueError):
                bind(self.folder, self.profile, deepcopy(self.gear), data)


if __name__ == "__main__":
    unittest.main()
