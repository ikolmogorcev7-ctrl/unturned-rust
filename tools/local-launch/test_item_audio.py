import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from item_audio import build, join


class ItemAudioTest(unittest.TestCase):
    def setUp(self):
        self.items = []
        self.events = []
        for kind, gain, fixed in [(1, 0.5, True), (2, 1, False)]:
            self.items.append({"kind": kind, "inventory": 0, "equip": None, "wear": None, "use": 1})
            calls = {name: {"definition": None} for name in ("Equip", "Wear", "Refill", "Aid")}
            calls.update(Inventory={"definition": 0}, World={"definition": 0})
            calls["Use"] = {
                "definition": 1, "fixed_pitch": fixed, "call_gain": gain, "onset": "action_start",
                "spatial": "player", "rolloff_m": [1, 32], "pitch": [1, 1] if fixed else [0.9, 1.1],
            }
            self.events.append({"id": kind, "events": calls})
        self.bank = {"items": self.items, "fracture": 2, "schema": 1}
        self.rules = {"items": self.events, "fracture": {"definition": 2}}

    def test_policies_belong_to_items_and_never_mutate_inputs(self):
        self.events.reverse()
        before = copy.deepcopy(self.bank)
        out = join(self.bank, self.rules)
        self.assertEqual(self.bank, before)
        self.assertEqual(out["schema"], 2)
        self.assertEqual([x["use_settings"] for x in out["items"]],
                         [{"gain": 0.5, "fixed_pitch": True}, {"gain": 1, "fixed_pitch": False}])

    def test_drinking_is_distinct_from_refilling_or_aid(self):
        calls = self.events[0]["events"]
        calls["Aid"] = calls["Use"].copy()
        join(self.bank, self.rules)
        calls["Aid"]["call_gain"] = 1
        with self.assertRaises(ValueError):
            join(self.bank, self.rules)
        calls["Aid"]["call_gain"] = 0.5
        calls["Refill"]["definition"] = 1
        with self.assertRaises(ValueError):
            join(self.bank, self.rules)

    def test_rejects_mismatched_event_definitions_and_invalid_calls(self):
        for key, value in (("fixed_pitch", 1), ("call_gain", -1), ("call_gain", float("nan")),
                           ("pitch", [0.9, 1.1]), ("rolloff_m", [1, 20]),
                           ("onset", "end"), ("definition", 0)):
            rules = copy.deepcopy(self.rules)
            rules["items"][0]["events"]["Use"][key] = value
            with self.assertRaises(ValueError):
                join(self.bank, rules)
        self.items.append(self.items[0])
        with self.assertRaises(ValueError):
            join(self.bank, self.rules)
        self.items.clear()
        with self.assertRaises(ValueError):
            join(self.bank, self.rules)

    def test_checks_hash_chain_before_writing_and_never_replaces_output(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            compact = path / "compact"
            compact.mkdir()
            pcm = compact / "interactions.pcm"
            pcm.write_bytes(bytes(4))
            self.bank["pcm_sha256"] = hashlib.sha256(pcm.read_bytes()).hexdigest()
            raw = json.dumps(self.bank).encode()
            (compact / "interactions.json").write_bytes(raw)
            self.rules["compact"] = {
                "pcm_sha256": self.bank["pcm_sha256"],
                "manifest_sha256": hashlib.sha256(raw).hexdigest(),
            }
            rules = json.dumps(self.rules).encode()
            (path / "events.json").write_bytes(rules)
            key = hashlib.sha256(rules).hexdigest()
            out = path / "output"
            with self.assertRaises(ValueError):
                build(path, "0" * 64, out)
            self.assertFalse(out.exists())
            build(path, key, out)
            with self.assertRaises(FileExistsError):
                build(path, key, out)
            pcm.write_bytes(bytes(8))
            with self.assertRaises(ValueError):
                build(path, key, path / "tampered")
            self.assertFalse((path / "tampered").exists())


if __name__ == "__main__":
    unittest.main()
