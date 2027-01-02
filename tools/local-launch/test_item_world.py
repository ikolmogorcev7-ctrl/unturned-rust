import copy
import hashlib
import json
import unittest

from item_world import encode, merge
from item_cards import with_spacing, enrich, notes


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

    def test_layout_supplement_is_bound_to_face_and_rejects_bad_pairs(self):
        raw = encode({"schema": 1, "point_size": 30, "padding": 8, "sha256": "atlas",
                      "glyphs": [{"code": c, "advance": 16} for c in (65, 232)]}, 32768)
        spacing = {"schema": 1, "for_glyphs_sha256": hashlib.sha256(raw).hexdigest(),
                   "for_r8_sha256": "atlas", "line_height": 31,
                   "rules": {"italic_shear": 0.25},
                   "shadow": {"packed_pad": 8, "source_quad_pad": 15},
                   "pairs": [[232, 65, 1], [65, 232, -3]]}
        result = with_spacing(raw, spacing)
        pairs = json.loads(result)["typography"]["pairs"]
        self.assertEqual(pairs, [["A", "è", -3], ["è", "A", 1]])
        self.assertEqual(result, with_spacing(raw, dict(spacing, pairs=spacing["pairs"][::-1])))
        for invalid in ({"for_r8_sha256": "wrong"}, {"line_height": 0},
                        {"rules": {"italic_shear": 2}}, {"for_glyphs_sha256": "other"}):
            with self.assertRaises(ValueError):
                with_spacing(raw, {**spacing, **invalid})
        for row in ([65, 232, 1], [65, 66, 0], [65, 65, -16], [65, 65, float("nan")]):
            with self.assertRaises(ValueError):
                with_spacing(raw, dict(spacing, pairs=spacing["pairs"] + [row]))

    def test_card_source_separates_static_rows_from_runtime_effects(self):
        heading = "<color=#FFFFFF>Common Display Name</color>"
        row = {"legacy": [heading], "lines": [heading, "", "<color=#BF1F1F>Warning</color>",
                                             "", "Width 2"]}
        card = {"id": 1, "size": [1, 1], "name": "A", "description": "B",
                "rarity": "Common", "variants": {"1": row, "2": row}}
        origin = {"by_id": {"1": card}}
        profile = self.profile
        entry = profile["catalog"][0]
        entry.update(name="A", rarity="common", details={"category": "raw", "description": "B"})
        result = enrich(profile, origin)["catalog"][0]["details"]
        self.assertEqual(result["category"], "Display Name")
        self.assertEqual(result["notes"], [{"text": "Warning", "warning": True, "gap_after": True},
                                           {"text": "Width 2", "warning": False}])
        self.assertEqual(entry["details"]["category"], "raw")
        card["variants"]["2"] = dict(row, lines=[heading, "", "Other"])
        with self.assertRaises(ValueError):
            enrich(profile, origin)
        entry["details"]["refill"] = {"use": "clip"}
        self.assertNotIn("notes", enrich(profile, origin)["catalog"][0]["details"])
        card["name"] = "B"
        with self.assertRaises(ValueError):
            enrich(profile, origin)
        for bad in (["z"] * 17, ["unclosed>"], [" "], ["è" * 65], ["a", "", "", "b"]):
            with self.assertRaises(ValueError):
                notes(bad)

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
