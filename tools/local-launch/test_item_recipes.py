import json
from pathlib import Path
import tempfile
import unittest

from item_recipes import digest, profile
from item_world import encode


class RecipePackTest(unittest.TestCase):
    def test_numeric_links_keep_other_rules_and_ui_intact(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            catalog = [{"definition": {"id": k}} for k in (700, 701)]
            raw = encode(dict(schema=1, catalog=catalog, items=[], waters=[]), 1024)
            art = encode(dict(schema=1, catalog=catalog, rules_sha256=digest(raw)), 1024)
            (root / "rules.json").write_bytes(raw)
            (root / "inventory.json").write_bytes(art)
            recipe = dict(product=701, material=700, operation="combine", count=2)
            result = profile(root, digest(art), [recipe])
            ui = json.loads(result["inventory.json"])
            self.assertEqual(ui["rules_sha256"], digest(result["rules.json"]))
            self.assertEqual(ui["catalog"], catalog)
            self.assertEqual(json.loads(result["rules.json"]), {**json.loads(raw), "recipes": [recipe]})
            self.assertEqual((root / "rules.json").read_bytes(), raw)
            for key in ["product", "material"]:
                with self.subTest(key=key), self.assertRaises(ValueError):
                    profile(root, digest(art), [{**recipe, key: 702}])
            with self.assertRaises(ValueError):
                profile(root, "0" * 64, [recipe])
            (root / "rules.json").write_bytes(raw + b" ")
            with self.assertRaises(ValueError):
                profile(root, digest(art), [recipe])
