import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from ground_steam import build, markers


def save(path, data):
    if not isinstance(data, bytes):
        data = json.dumps(data).encode()
    path.write_bytes(data)
    return hashlib.sha256(data).hexdigest()


class MarkerTests(unittest.TestCase):
    def setUp(self):
        self.shapes = [{"kind": n, "shape": {"indices": [0, 1, 2]}} for n in (1, 2)]
        self.hot = dict(id=1, indices=3, asset_guid="a", model_guid="m", node=-11,
                        anchor="Model/Effect", prefab="test/item.prefab", root=5)
        self.rows = [dict(id=2), self.hot]
        self.model = dict(path="Test/Item.prefab", guid="m", root="5",
                          anchor="Model/Effect", node="-11")
        self.recipes = [dict(id=1, guid="a", models=dict(item=self.model))]

    def test_require_one_recipe_per_marked_item(self):
        result = markers(self.shapes, self.rows, self.recipes)
        self.assertEqual(result, [dict(kind=1, asset_guid="a", model_guid="m", node=-11,
                                       anchor="Model/Effect", prefab="test/item.prefab", root=5)])
        for rows, recipes in [(self.rows[1:], self.recipes), (self.rows * 2, self.recipes),
                              (self.rows, []), (self.rows, self.recipes * 2),
                              ([dict(id=2, node=3), self.hot], self.recipes)]:
            with self.assertRaises(ValueError):
                markers(self.shapes, rows, recipes)

    def test_mismatched_asset_or_held_marker(self):
        for key, value in dict(id=True, asset_guid="other", model_guid="held", root=5.0,
                               prefab="test/equipable.prefab", anchor="Bone/Effect", node=11,
                               indices=4).items():
            with self.subTest(key=key), self.assertRaises(ValueError):
                markers(self.shapes, [dict(id=2), {**self.hot, key: value}], self.recipes)

    def test_pins_are_checked_before_writing_two_new_manifests(self):
        with tempfile.TemporaryDirectory() as name:
            base = Path(name)
            folder = base / "held" / "particles"
            folder.mkdir(parents=True)
            bank = save(folder / "steam.json", dict(models=self.recipes))
            rgba = save(folder / "steam.rgba", bytes(4))
            pins = dict(json_sha256=bank, rgba_sha256=rgba)
            gear = save(base / "equipment.json", dict(particles=pins))
            sheet = save(base / "ground.rgba", bytes(4))
            page = dict(sha256=sheet, shapes=self.shapes)
            ground = save(base / "ground.json", dict(page=page))
            header = dict(equipment_sha256=gear, ground_sha256=ground)
            digest = save(base / "inventory.json", header)
            controls = base / "controls.json"
            args = base, digest, controls, save(controls, self.rows)
            target = base / "new"
            first = build(*args, target)
            self.assertEqual(first, build(*args, base / "repeat"))
            self.assertEqual(sorted(p.name for p in target.iterdir()),
                             ["ground.json", "inventory.json"])
            self.assertEqual(json.loads((base / "inventory.json").read_bytes()), header)
            data = (target / "ground.json").read_bytes()
            self.assertEqual(json.loads((target / "inventory.json").read_bytes()),
                             dict(header, ground_sha256=hashlib.sha256(data).hexdigest()))
            model = json.loads(data)["page"]
            self.assertEqual(model.pop("particles"), markers(self.shapes, self.rows, self.recipes))
            self.assertEqual(model, page)
            with self.assertRaises(FileExistsError):
                build(*args, target)
            for path in [controls, base / "ground.rgba", folder / "steam.rgba",
                         folder / "steam.json", base / "inventory.json", base / "ground.json",
                         base / "equipment.json"]:
                data = path.read_bytes()
                path.write_bytes(data + b"x")
                with self.subTest(path=path), self.assertRaises(ValueError):
                    build(*args, base / "bad")
                self.assertFalse((base / "bad").exists())
                path.write_bytes(data)
