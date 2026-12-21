"""Rules are the only item file a dedicated simulation needs."""
import json
from pathlib import Path
import struct
import tempfile
import unittest

import gameplay_rules as g


class GameplayRules(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.profile = self.root / "inventory.json"
        data = b"RIGACT01" + bytes(32) + struct.pack("<I", 30)
        (self.root / "anim_Equip.bin").write_bytes(data)
        pin = self.put("animations", dict(actions=[
            dict(id="Equip", packed=True, sha256=g.digest(data))]))
        self.put("preview", dict(animation_set_sha256=pin))
        shape = dict(vertices=[[-1, -2, -3], [1, 2, 3], [99, 99, 99]], indices=[0, 1, 0])
        models = [dict(kind=13, action="Equip", shape=shape)]
        item = dict(kind=13, center=[0, 0, 0], size=[1, 1, 1])
        self.obj = dict(
            hands=dict(page=2, size=[5, 3]), nearby=dict(page=8, size=[8, 3]),
            equipment_sha256=self.put("equipment", dict(models=models)),
            ground_sha256=self.put("ground", dict(colliders=[item], shapes=[])),
            catalog=[dict(definition=dict(id=13, size=[1, 1]), name="localized",
                          details=dict(usable=True, health=10, food=55,
                                       treatment=dict(ticks=322, action="Use")))],
            items=[dict(id=11, kind=13, place=dict(page=2, cell=[0, 0]))],
            condition=[dict(item=11, percent=49)])

    def put(self, name, obj):
        data = g.encoded(obj)
        (self.root / (name + ".json")).write_bytes(data)
        return g.digest(data)

    def rules(self):
        self.put("inventory", self.obj)
        return g.build(self.profile, self.root)

    def test_physics_export_is_bound_to_verified_map_and_omits_art(self):
        pin = self.put("scene", dict(spawn=[0, 0, 0], texture="art-only", box_colliders=[],
                                     triangle_colliders=[], ladders=[],
                                     terrain=dict(origin=[-1, -1], dimensions=[2, 2],
                                                  spacing=2, heights=[0]*4, shader="art-only")))
        ground = json.loads((self.root / "ground.json").read_bytes())
        ground.update(spawns=[dict(kind=13, quality=71)], scene_sha256=pin)
        self.obj["ground_sha256"] = self.put("ground", ground)
        self.put("inventory", self.obj)
        path = self.root / "scene.json"
        payload = g.build(self.profile, self.root, path)
        self.assertNotIn(b"art-only", payload)
        output = json.loads(payload)
        self.assertEqual(output["geometry"]["terrain"]["heights"], [0]*4)
        self.assertEqual(output["spawns"][0]["quality"], 71)
        path.write_bytes(path.read_bytes() + b" ")
        with self.assertRaises(ValueError):
            g.build(self.profile, self.root, path)

    def test_numeric_only_and_stable_across_localization(self):
        first = self.rules()
        self.obj["catalog"][0]["name"] = "another label"
        self.assertEqual(self.rules(), first)
        rules = json.loads(first)
        self.assertEqual(rules["items"][0]["quality"], 49)
        r = rules["catalog"][0]
        self.assertEqual(r["equip_ticks"], 30)
        self.assertEqual(r["action"]["consume"]["effect"]["food"], 55)
        self.assertEqual(r["ground"]["pivot"], [0, 3, 0])
        self.assertNotIn(b"Equip", first)

    def test_tampered_clock_and_out_of_bounds_mesh_rejected(self):
        (self.root / "anim_Equip.bin").write_bytes(bytes(44))
        with self.assertRaisesRegex(ValueError, "hash mismatch"):
            self.rules()
        for bad in (-1, 1, True):
            with self.assertRaises(ValueError):
                g.ground(dict(vertices=[[0, 0, 0]], indices=[0, bad, 0]), {})

    def test_reject_ambiguous_sources(self):
        self.obj["condition"] *= 2
        with self.assertRaises(ValueError):
            self.rules()
        self.obj["condition"] = []
        self.obj["catalog"] *= 2
        with self.assertRaises(ValueError):
            self.rules()
        with self.assertRaises(ValueError):
            g.action(dict(treatment={}, refill={}))
        with self.assertRaises(ValueError):
            g.duration(self.root, {}, "../bad")

    def test_ordered_postures_are_independent_of_clip_and_fade(self):
        bank = json.loads((self.root / "animations.json").read_bytes())
        bank["gestures"] = [
            dict(id="wave", clip="not-a-rule"),
            dict(id="rest", hold=dict(fade_ticks=15, stance="crouch")),
            dict(id="hold", hold=dict(fade_ticks=1))]

        def build():
            pin = self.put("animations", bank)
            self.put("preview", dict(animation_set_sha256=pin))
            return self.rules()

        expected = build()
        self.assertEqual(json.loads(expected)["gestures"], [
            dict(id="wave", hold=None), dict(id="rest", hold=dict(stance="crouch")),
            dict(id="hold", hold={})])
        bank["gestures"][0]["clip"] = "replacement"
        bank["gestures"][1]["hold"]["fade_ticks"] = 0
        self.assertEqual(expected, build())
        bank["gestures"].reverse()
        self.assertNotEqual(expected, build())
