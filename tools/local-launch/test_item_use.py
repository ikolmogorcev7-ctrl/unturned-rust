import unittest

from item_use import bind
from item_world import INVENTORY_LIMIT, encode


class JoinUseTest(unittest.TestCase):
    def setUp(self):
        actions = {k: dict(path_id=str(-1 - i), ticks60=30 + i, slot=i, enabled=k != 'Aid')
                   for i, k in enumerate(('Equip', 'Use', 'Aid'))}
        effects = dict(health=3, food=20, water=0, bleeding='None', bones='Heal', energy=5,
                       oxygen=0, virus=2, disinfectant=0, vision=0, warmth=0, experience=0,
                       apply='finish')
        self.source = dict(id=5, type='Food', guid='abc', animations=actions, effects=effects,
                           audio=dict(pitch=[1, 1]), consumption=dict(quantity=1, can_equip=True,
                           remove_on_success=True, self_rewards=[]))
        self.model = dict(id=5, guid='abc', instance_name='fruit', hook='LeftHook', model='tree',
                          actions=[dict(name=k, clip=v['path_id'], duration_ticks=v['ticks60'],
                                        slot=v['slot'], enabled=v['enabled'])
                                   for k, v in actions.items()])
        self.motion = dict(guid='abc', instance='fruit', hook='LeftHook', model='tree',
                           actions={k: dict(id='hand_' + k, path_id=v['path_id'], ticks=v['ticks60'])
                                    for k, v in actions.items() if v['enabled']})
        self.details = dict(health=3, food=20, water=0, usable=True, bleeding=False, bones=True)
        self.profile = dict(catalog=[dict(definition=dict(id=5), details=self.details),
                                     dict(definition=dict(id=6), details={})])

    def join(self, **kwargs):
        return bind(self.profile, dict(items=[self.source]), dict(items={'5': self.motion}),
                    dict(items=[self.model]), 'warning', **kwargs)

    def test_self_use_preserves_clip_identity_and_ignores_disabled_aid(self):
        parts, pending = self.join()
        self.assertEqual(pending, [])
        self.assertEqual(parts[5]['actions'], [
            dict(role='Equip', arms='hand_Equip', path_id=-1),
            dict(role='Use', arms='hand_Use', path_id=-2)])
        self.assertEqual(self.details['treatment'], dict(action='hand_Use', ticks=31,
                                                        energy=5, virus=2, fixed_pitch=True))
        self.assertEqual(self.details['spoilage_warning'], 'warning')
        self.assertEqual(self.profile['catalog'][1]['details'], {})
        self.assertEqual(self.join(), (parts, pending))

    def test_exceptions_cannot_inherit_partial_actions(self):
        for key in ('vision', 'warmth', 'experience', 'explosion'):
            with self.subTest(key=key):
                self.source['effects'][key] = 1
                self.assertEqual(self.join()[1], [5])
                self.assertNotIn('treatment', self.details)
                self.source['effects'][key] = 0
        self.source['consumption']['self_rewards'] = ['flag']
        self.assertEqual(self.join()[1], [5])
        self.details['treatment'] = dict(action='legacy')
        with self.assertRaises(ValueError):
            self.join()

    def test_timed_actions_keep_both_clocks_and_still_require_rewards(self):
        self.source['effects'].update(vision=20, warmth=75)
        self.source['consumption']['self_rewards'] = ['bowl']
        self.assertEqual(self.join(timed=True)[1], [5])
        self.assertNotIn('treatment', self.details)
        self.source['consumption']['self_rewards'] = []
        self.assertEqual(self.join(timed=True)[1], [])
        self.assertEqual(self.details['treatment']['vision'], 20)
        self.assertEqual(self.details['treatment']['warmth'], 75)
        with self.assertRaises(ValueError):
            self.join()

    def test_reject_crossed_sources_and_roles(self):
        for target, key, value in [(self.motion, 'hook', 'RightHook'),
                                   (self.model, 'instance_name', 'other'),
                                   (self.model, 'guid', 'different'),
                                   (self.motion['actions']['Use'], 'ticks', 30),
                                   (self.model['actions'][0], 'clip', '-2'),
                                   (self.model['actions'][1], 'slot', 0),
                                   (self.model['actions'][2], 'enabled', True),
                                   (self.model, 'actions', self.model['actions'][:2]),
                                   (self.source['audio'], 'pitch', [1, 2]),
                                   (self.details, 'health', 5)]:
            old = target[key]
            target[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.join()
            target[key] = old

    def reward_inputs(self):
        self.profile["catalog"][0].update(name="Lunch", definition=dict(id=5, size=[1, 1]))
        self.profile["catalog"][1].update(name="Dish", details={"usable": True})
        self.source.update(dat_sha256="hash")
        grant = dict(kind=6, guid="target", amount=1, quality=100, origin="CRAFT",
                     auto_equip=False, play_effect=False, state=[0] * 21)
        link = dict(id=5, guid="abc", name="Lunch", size=[1, 1], sha256="hash",
                    stats=self.source["effects"].copy(), grant=grant.copy())
        spec = dict(type="Item", id=6, guid="target", name="Dish", dat="dish",
                    sha256="src", amount=1)
        self.source["consumption"]["self_rewards"] = [spec]
        record = dict(id=6, type="Storage", guid="target", dat="dish", dat_sha256="src",
                      equippable=True, reward=grant.copy())
        return (dict(by_id={"5": link}, by_guid={"abc": 5}, rewards={"6": grant}),
                dict(by_id={"6": record}, by_guid={"target": 6}))

    def test_return_preserves_initial_state_and_cannot_be_applied_twice(self):
        ref = self.reward_inputs()
        self.assertEqual(self.join()[1], [5])
        self.assertEqual(self.join(rewards=ref)[1], [])
        self.assertEqual(self.details["treatment"]["reward"], {"item": 6})
        self.assertEqual(self.profile["catalog"][1]["definition"]["initial_state"], "display")
        self.assertEqual(self.join(rewards=ref)[1], [])
        with self.assertRaises(ValueError):
            self.join()

    def test_reject_foreign_definitions_and_non_pristine_or_ambiguous_grants(self):
        table, index = self.reward_inputs()
        target = self.profile["catalog"][1]["definition"]
        link = table["by_id"]["5"]
        grant = link["grant"]
        spec, = self.source["consumption"]["self_rewards"]
        for obj, field, invalid in [
                (spec, "id", 5), (spec, "amount", 2), (spec, "guid", "other"),
                (table["by_guid"], "abc", 90), (index["by_guid"], "target", 22),
                (link, "stats", {}), (link, "set_flag", [12, 1]), (link, "sha256", "other"),
                (target, "storage", {"page": 3}), (target, "initial_state", "empty"),
                (grant, "quality", 1), (grant, "auto_equip", True), (grant, "play_effect", True),
                (grant, "origin", "ADMIN"), (grant, "state", [1] * 21)]:
            old = obj.get(field)
            obj[field] = invalid
            with self.subTest(field=field), self.assertRaises(ValueError):
                self.join(rewards=(table, index))
            if old is None:
                del obj[field]
            else:
                obj[field] = old
        self.assertNotIn("initial_state", target)
        self.assertNotIn("treatment", self.details)

    def test_flag_is_independent_of_container_and_checks_type(self):
        table, index = self.reward_inputs()
        link = table["by_id"]["5"]
        del link["grant"]
        link["set_flag"] = [62, 1]
        spec = dict(type="Flag_Bool", flag=62, value=1)
        self.source["consumption"]["self_rewards"] = [spec]
        with self.assertRaises(ValueError):
            self.join(rewards=(table, index))
        spec["value"] = True
        self.join(rewards=(table, index))
        self.assertEqual(self.details["treatment"]["reward"], {"flag": {"id": 62, "value": True}})
        self.assertNotIn("initial_state", self.profile["catalog"][1]["definition"])

    def test_size_cap_uses_encoded_bytes(self):
        self.assertEqual(INVENTORY_LIMIT, 96 * 1024)
        fits = 'è' * (INVENTORY_LIMIT // 2 - 1)
        self.assertEqual(len(encode(fits, INVENTORY_LIMIT)), INVENTORY_LIMIT)
        with self.assertRaises(ValueError):
            encode(fits + 'x', INVENTORY_LIMIT)
