import hashlib
import json
import tempfile
import unittest
from pathlib import Path

from held_forward import qualified


class TestForward(unittest.TestCase):
    def test_only_audited_inputs_can_be_joined(self):
        def write(path, data):
            blob = json.dumps(data).encode()
            path.write_bytes(blob)
            return hashlib.sha256(blob).hexdigest()

        with tempfile.TemporaryDirectory() as directory:
            index, proof = (Path(directory) / n for n in ("index", "proof"))
            original = dict(texture="t", mode=1, source_sha256="b" * 64, cutoff=0.25)
            bank = dict(schema=1, materials={"m": original},
                        textures={"t": {"sha256": "a" * 64}})
            row = dict(material="m", descriptor=original, texture_sha256="a" * 64, shader_id="123")
            audit = dict(schema=1, materials=[row], shader_sha256="1" * 64,
                         held_sha256=write(index, bank), decal_stencil_required_in_deferred=True)
            pin = write(proof, audit)
            output = qualified(index, proof, pin)
            self.assertEqual(output["materials"]["m"]["forward"]["keywords"], ["_ALPHATEST_ON"])
            self.assertEqual(json.loads(index.read_bytes()), bank)
            for bad in (dict(audit, materials=[]), dict(audit, materials=[row, row]),
                        dict(audit, materials=[dict(row, texture_sha256="f" * 64)]),
                        dict(audit, materials=[dict(row, descriptor=dict(original, cutoff=0.5))]),
                        dict(audit, decal_stencil_required_in_deferred=False)):
                changed = write(proof, bad)
                for key in (pin, changed):
                    with self.assertRaises(ValueError):
                        qualified(index, proof, key)
            write(proof, audit)
            write(index, dict(bank, extra=0))
            with self.assertRaises(ValueError):
                qualified(index, proof, pin)
