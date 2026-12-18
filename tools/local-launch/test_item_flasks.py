import copy
import unittest

from item_flasks import bind


class FlaskTest(unittest.TestCase):
    def setUp(self):
        actions = {name: {"path_id": str(i), "ticks": 30 + i, "id": f"h_{i}"}
                   for i, name in enumerate(("Equip", "Use", "Refill"))}
        self.bindings = {"items": {"9": {"guid": "test", "actions": actions}}}
        self.ground = {"scene_sha256": "abc"}
        self.inventory = {"catalog": [
            {"definition": {"id": 8}, "details": {}},
            {"definition": {"id": 9}, "details": {}, "name": "Flask"}],
            "items": [{"kind": 9, "water": 3, "quality": 0}, {"kind": 9}]}
        states = [{"state": n, "water": w, "immunity": delta}
                  for n, (w, delta) in enumerate([(0, 0), (20, 0), (5, -15), (12, -8)])]
        self.reference = {
            "items": {"9": {"guid": "test", "id": 9, "name": "Flask", "states": states}},
            "tutorial": {"sha256": "abc", "volume": {
                "center_native": [1, 2, 3], "scale": [8, 2, 8], "water": 2, "shape": "open box"}},
            "animations": {name: {"path_id": a["path_id"], "ticks60": a["ticks"], "enabled": True}
                           for name, a in actions.items()}}

    def test_only_matched_definition_changes_and_instances_keep_contents(self):
        old = copy.deepcopy(self.inventory)
        self.assertEqual(bind(self.inventory, self.ground, self.reference, self.bindings), 1)
        self.assertEqual(old["items"], self.inventory["items"])
        self.assertEqual(old["catalog"][0], self.inventory["catalog"][0])
        entry = self.inventory["catalog"][1]
        self.assertEqual(entry["definition"]["flask"]["clean_water"], 20)
        self.assertFalse(entry["details"]["show_quality"])
        self.assertEqual(entry["details"]["refill"], {
            "drink": {"action": "h_1", "ticks": 31}, "refill": {"action": "h_2", "ticks": 32}})
        self.assertEqual(self.ground["waters"][0]["center"], [1, 2, 3])
        with self.assertRaises(ValueError):
            bind(self.inventory, self.ground, self.reference, self.bindings)

    def test_reject_ambiguous_mappings_wrong_effects_and_wrong_map(self):
        for key in ("guid", "state", "scene", "animation", "volume", "duplicate"):
            ref = copy.deepcopy(self.reference)
            profile = copy.deepcopy(self.inventory)
            if key == "guid":
                ref["items"]["9"]["guid"] = "other"
            if key == "state":
                ref["items"]["9"]["states"][2]["immunity"] = -14
            if key == "scene":
                ref["tutorial"]["sha256"] = "other"
            if key == "volume":
                ref["tutorial"]["volume"]["water"] = 0
            if key == "animation":
                ref["animations"]["Use"]["path_id"] = "0"
            if key == "duplicate":
                profile["catalog"].append(profile["catalog"][1])
            with self.subTest(key=key), self.assertRaises(ValueError):
                bind(profile, self.ground, ref, self.bindings)
