"""Run with python -B -m unittest discover -s tools/local-launch -p test_weapon_audit.py."""
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from weapon_audit import allowed, fields, modes


class WeaponAuditTests(unittest.TestCase):
    def test_numeric_zero_is_not_an_unspecified_caliber(self):
        parts = {1: dict(slot='Barrel', calibers=[]), 2: dict(slot='Barrel', calibers=[0])}
        base = dict(caliber='1', hook_barrel='')
        self.assertEqual(allowed(base, parts)['slots']['Barrel'], [1])
        base.update(requires_nonzero_attachment_caliber='true')
        self.assertEqual(allowed(base, parts)['slots']['Barrel'], [])
        base['caliber'] = '0'
        self.assertEqual(allowed(base, parts)['slots']['Barrel'], [2])

    def test_hooks_and_distinct_attachment_calibers(self):
        parts = {1: dict(slot='Magazine', calibers=[3]), 2: dict(slot='Magazine', calibers=[4]),
                 3: dict(slot='Grip', calibers=[3, 5]), 4: dict(slot='Grip', calibers=[4]),
                 5: dict(slot='Sight', calibers=[])}
        d = dict(magazine_calibers='1', magazine_caliber_0='3', hook_grip='')
        self.assertEqual(allowed(d, parts)['slots'], {'Magazine': [1], 'Grip': [3]})
        d.update(attachment_calibers='1', attachment_caliber_0='4')
        self.assertEqual(allowed(d, parts)['slots'], {'Magazine': [1], 'Grip': [4]})
        d.update(allow_magazine_change='false')
        self.assertEqual(allowed(d, parts)['slots'], {'Grip': [4]})

    def test_cycle_starts_with_spawn_mode(self):
        self.assertEqual(modes(dict(auto='', safety='', semi='')), ['Auto', 'Safety', 'Semi'])
        self.assertEqual(modes(dict(semi='', bursts='3')), ['Semi', 'Burst'])
        self.assertEqual(modes(dict(semi='', bursts='0', safety='')), ['Semi', 'Safety'])
        self.assertEqual(modes(dict(auto='', safety='', semi='', bursts='3')),
                         ['Auto', 'Burst', 'Safety', 'Semi'])

    def test_nested_recipe_id_is_not_part_of_the_definition(self):
        with TemporaryDirectory() as folder:
            p = Path(folder) / 'Example.dat'
            p.write_text('ID 13\nMagazine "abc" // table\nSemi\n\tID 99\n', encoding='utf-8-sig')
            self.assertEqual(fields(p), dict(id='13', magazine='abc', semi=''))


if __name__ == '__main__':
    unittest.main()
