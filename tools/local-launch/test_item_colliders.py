"""Source-free regression tests. Run with python -B tools/local-launch/test_item_colliders.py."""
import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from item_colliders import extract, sources, verify


PREFAB = """--- !u!1 &100
GameObject:
  m_Name: Item
  m_Component:
  - component: {fileID: 11}
  - component: {fileID: 12}
  m_Layer: 13
  m_IsActive: 1
--- !u!4 &11
Transform:
  m_GameObject: {fileID: 100}
  m_Father: {fileID: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
--- !u!65 &12
BoxCollider:
  m_GameObject: {fileID: 100}
  m_Material: {fileID: 0}
  m_IsTrigger: 0
  m_Enabled: 1
  m_Size: {x: 1, y: 0.25, z: 0.8}
  m_Center: {x: 0, y: -0.02, z: 0.3}
"""


class Colliders(unittest.TestCase):
    def test_bom_applies_to_all_first_fields_and_hashes_original_dat(self):
        with TemporaryDirectory() as tmp:
            items, prefabs = Path(tmp)/"Items", Path(tmp)/"prefabs"
            dat = items/"Base"/"Asset.dat"
            dat.parent.mkdir(parents=True)
            for name, width in (("base", "1"), ("other", "2")):
                target = prefabs/name/"Item.prefab"
                target.parent.mkdir(parents=True)
                target.write_bytes(PREFAB.replace("m_Size: {x: 1", "m_Size: {x: " + width).encode())
            for eol in ("\n", "\r\n"):
                for first, error in [
                    ("Pro", "missing source IDs"),
                    ("Exclude_From_Master_Bundle", "check bundle path"),
                    ("Bundle_Path_Include_Filename", "check bundle path"),
                    ("Master_Bundle_Override other.masterbundle", "unsupported bundle"),
                    ("Master_Bundle_Override core.masterbundle", None),
                    ("Bundle_Override_Path /Items/Other", None),
                    ("ID 42", None),
                ]:
                    with self.subTest(eol=eol, first=first):
                        text = first + eol + ("Type Food" if first == "ID 42" else "ID 42") + eol
                        raw = text.encode("utf-8-sig")
                        dat.write_bytes(raw)
                        if error:
                            with self.assertRaisesRegex(ValueError, error):
                                sources(items, prefabs, {42})
                            continue
                        (box, receipt), = sources(items, prefabs, {42})
                        folder = "other" if first.startswith("Bundle_Override_Path") else "base"
                        self.assertEqual(receipt["prefab"], folder + "/Item.prefab")
                        self.assertEqual(box["size"][0], 2 if folder == "other" else 1)
                        self.assertEqual(receipt["dat_sha256"], hashlib.sha256(raw).hexdigest())
                        dat.write_bytes(text.encode())
                        (plain, plain_receipt), = sources(items, prefabs, {42})
                        self.assertEqual(box, plain)
                        self.assertNotEqual(receipt["dat_sha256"], plain_receipt["dat_sha256"])

    def test_new_kind_and_signed_center(self):
        row = extract(45000, PREFAB)
        self.assertEqual(row, {"kind": 45000, "size": [1., .25, .8], "center": [0., -.02, -.3]})
        verify([row], [dict(row, center=[-0., -.02, -.30000001])])

    def test_refuse_unsupported_physics(self):
        for old, new in [
            ("m_Layer: 13", "m_Layer: 9"), ("m_IsTrigger: 0", "m_IsTrigger: 1"),
            ("m_IsActive: 1", "m_IsActive: 0"), ("m_Enabled: 1", "m_Enabled: 0"),
            ("m_Father: {fileID: 0}", "m_Father: {fileID: 3}"),
            ("m_Material: {fileID: 0}", "m_Material: {fileID: 7}"),
            ("m_LocalScale: {x: 1", "m_LocalScale: {x: 100"),
            ("m_Size: {x: 1", "m_Size: {x: -1"), ("z: 0.3", "z: NaN"),
            ("BoxCollider:", "CapsuleCollider:"), ("&12", "&21"),
            ("m_Center:", "m_Other:"),
        ]:
            with self.subTest(old=old), self.assertRaises(ValueError):
                extract(1, PREFAB.replace(old, new))
        with self.assertRaises(ValueError):
            extract(1, PREFAB + "--- !u!65 &21\nBoxCollider:\n")

    def test_verify_rejects_mismatch_and_duplicates(self):
        row = extract(10, PREFAB)
        for actual in [[], [row, row], [dict(row, kind=3)], [dict(row, size=[1., .3, .8])],
                       [dict(row, center=[0., -.02, .3])]]:
            with self.subTest(actual=actual), self.assertRaises(ValueError):
                verify([row], actual)


if __name__ == "__main__":
    unittest.main()
