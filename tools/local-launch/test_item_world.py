import copy
import unittest

from item_world import merge


def item(kind):
    return {"definition": {"id": kind, "size": [1, 1]}, "details": {}}


class ItemWorldTest(unittest.TestCase):
    def setUp(self):
        self.profile = {"schema": 2, "catalog": [item(1), item(2)]}
        self.profile["catalog"][1]["details"]["treatment"] = {"ticks": 51}
        self.base = {"schema": 1, "shapes": [{"kind": 1}, {"kind": 2}],
                     "colliders": [{"kind": 1}, {"kind": 2}], "spawns": [{"kind": 3}]}
        self.extra = {"catalog": [item(2), item(3)]}
        self.extra["catalog"][0]["definition"]["slot"] = "none"
        self.extra["catalog"][0]["details"]["health"] = 25
        self.models = {"shapes": [{"kind": 2}, {"kind": 3}],
                       "colliders": [{"kind": 2, "size": 1}, {"kind": 3}]}

    def run_merge(self, subset=False):
        return merge(self.profile, self.base, self.extra, self.models, "texture", subset)

    def test_replace_by_id_and_preserve_hidden_spawns_and_actions(self):
        before = copy.deepcopy((self.profile, self.base, self.extra))
        for limited in (False, True):
            profile, ground = self.run_merge(limited)
            self.assertEqual(len(profile["catalog"]), 2 if limited else 3)
            self.assertEqual(len(profile["catalog"]), len(ground["colliders"]))
            self.assertEqual(ground["colliders"][1]["size"], 1)
            self.assertEqual(ground["shapes"], [{"kind": 1}])
            self.assertEqual(len(ground["page"]["shapes"]), 1 if limited else 2)
            self.assertEqual(ground["spawns"], self.base["spawns"])
            self.assertEqual(profile["catalog"][1]["details"],
                             {"treatment": {"ticks": 51}, "health": 25})
        self.assertEqual((self.profile, self.base, self.extra), before)

    def test_normal_map_rolls_only_newly_resolved_kinds_on_request(self):
        self.base["spawns"] = [{"kind": n, "quality": 100} for n in (1, 2, 3, 4)]
        _, updated = merge(self.profile, self.base, self.extra, self.models, "texture", False, True)
        self.assertEqual([x["quality"] for x in updated["spawns"]], [100, 100, None, 100])
        self.assertEqual([x["quality"] for x in self.base["spawns"]], [100] * 4)

    def test_reject_ambiguous_or_incomplete_resources(self):
        for key in ("colliders", "shapes"):
            entries = self.models[key]
            entries.append(entries[0])
            with self.assertRaises(ValueError):
                self.run_merge()
            entries.pop()
            last = entries.pop()
            with self.assertRaises(ValueError):
                self.run_merge()
            entries.append(last)
        self.extra["catalog"][0]["definition"]["size"] = [2, 1]
        with self.assertRaises(ValueError):
            self.run_merge()


if __name__ == "__main__":
    unittest.main()
