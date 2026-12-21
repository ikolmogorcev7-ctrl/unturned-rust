"""Audit stock weapon definitions against local exported hooks. No assets are copied."""
import argparse
import json
import re
from pathlib import Path

SLOTS = ('Sight', 'Tactical', 'Grip', 'Barrel', 'Magazine')


def fields(path):
    data = {}
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        # Stock DAT recipes may also have an ID. Only use the top-level definition.
        line = line.partition('//')[0].rstrip()
        if not line or line[0].isspace() or not line[0].isalpha():
            continue
        key, *value = line.split(maxsplit=1)
        data[key.lower()] = value[0].strip('"') if value else ''
    return data


def scan(root):
    for path in sorted(root.rglob('*.dat')):
        if path.stem.lower() not in (path.parent.name.lower(), 'asset'):
            continue
        d = fields(path)
        if 'pro' in d or d.get('type', '').title() not in ('Gun', *SLOTS):
            continue
        yield path, d


def calibers(data, prefix=''):
    return [int(data[f'{prefix}caliber_{i}']) for i in range(int(data.get(prefix + 'calibers', 0)))]


def allowed(gun, parts):
    mags = calibers(gun, 'magazine_')
    if mags:
        mounts = calibers(gun, 'attachment_') or mags
    else:
        mounts = mags = [int(gun.get('caliber', 0))]
    require = gun.get('requires_nonzero_attachment_caliber', 'false').lower() == 'true'
    result = {}
    for slot in SLOTS:
        if slot == 'Magazine':
            if gun.get('allow_magazine_change', 'true').lower() == 'false':
                continue
        elif 'hook_' + slot.lower() not in gun:
            continue
        ids = mags if slot == 'Magazine' else mounts
        result[slot] = [i for i, part in parts.items() if part['slot'] == slot and
                        (any(c in ids for c in part['calibers']) or (not part['calibers'] and not require))]
    return {'magazine_calibers': mags, 'attachment_calibers': mounts, 'slots': result}


def modes(d):
    flags = [m for m in ('Safety', 'Semi', 'Auto') if m.lower() in d]
    if int(d.get('bursts', 0)) > 0:
        flags.append('Burst')
    first = next(m for m in ('Auto', 'Semi', 'Burst', 'Safety') if m in flags)
    offset = flags.index(first)
    return flags[offset:] + flags[:offset]


def audit(root, export):
    parts, guns, ids = {}, {}, set()
    for path, d in scan(root):
        kind = int(d['id'])
        if kind in ids:
            raise ValueError(f'Duplicate ID {kind}')
        ids.add(kind)
        dat = path.relative_to(root)
        folder = d.get('bundle_override_path', 'items/' + dat.parent.as_posix())
        model = export / folder.lower().lstrip('/')
        local = path.parent / 'English.dat'
        name = fields(local).get('name') if local.is_file() else None
        slot = d['type'].title()
        row = dict(name=name, path=dat.as_posix(), guid=d['guid'])
        if slot == 'Gun':
            action = d['action'].lower()
            default = {'string': 16, 'rocket': 64}.get(action, 512)
            guns[kind] = row
            row.update(cycle=modes(d), bursts=int(d.get('bursts', 0)), turret='turret' in d,
                       default={s: d[s.lower()] for s in SLOTS if s.lower() in d},
                       ammo_per_shot=int(d.get('ammo_per_shot', 1)), action=action,
                       audio_distance=float(d.get('gunshot_rolloff_distance', default)),
                       item_hooks=hooks(model / 'Item.prefab'), data=d)
        else:
            parts[kind] = row
            row.update(slot=slot, calibers=calibers(d), rarity=d.get('rarity', 'Common'))
            if slot == 'Magazine':
                row['capacity'] = int(d['amount'])
            elif slot == 'Barrel':
                silenced = 'silenced' in d
                row.update(silenced=silenced, braked='braked' in d, volume=float(d.get('volume', 1)),
                           rolloff=float(d.get('gunshot_rolloff_distance_multiplier', 0.5 if silenced else 1)),
                           wear=int(d.get('durability', 0)), sound=(model / 'Shoot.ogg').is_file(),
                           muzzle='Muzzle' in hooks(model / 'Barrel.prefab'))
    parts = dict(sorted(parts.items()))
    guids = {p['guid'].lower(): i for i, p in parts.items()}
    spawns = {}
    for gun in guns.values():
        d = gun.pop('data')
        gun.update(allowed(d, parts))
        gun['map_magazines'] = {d[f'magazine_replacement_{i}_map']: int(d[f'magazine_replacement_{i}_id'])
                                for i in range(int(d.get('magazine_replacements', 0)))}
        for name, magazine in gun['map_magazines'].items():
            if magazine not in gun['slots'].get('Magazine', []):
                raise ValueError(f'Check replacement for {name} in {gun["path"]}')
        for slot, value in gun['default'].items():
            guid = value.replace('-', '').lower()
            if slot == 'Magazine' and len(guid) == 32 and guid not in guids:
                # The stock paintball gun references a flat Spawn table by GUID.
                if not spawns:
                    for path in (root.parent / 'Spawns' / 'Items').rglob('*.dat'):
                        if path.stem.lower() == path.parent.name.lower():
                            table = fields(path)
                            if table.get('type') == 'Spawn' and 'guid' in table:
                                spawns[table['guid'].lower()] = table
                table = spawns[guid]
                weights = [{'id': int(table[f'table_{n}_asset_id']), 'weight': int(table[f'table_{n}_weight'])}
                           for n in range(int(table['tables']))]
                if not weights or any(w['id'] not in gun['slots'][slot] or w['weight'] <= 0 for w in weights):
                    raise ValueError(f'Check magazine table {guid}')
                gun['default'][slot] = {'spawn': guid, 'choices': weights}
                continue
            i = guids[guid] if slot == 'Magazine' and len(guid) == 32 else int(value)
            gun['default'][slot] = i
            if i and parts[i]['slot'] != slot:
                raise ValueError(f'Invalid default {i} in {slot}')
    return dict(guns=dict(sorted(guns.items())), parts=parts)


def hooks(path):
    names = re.findall(r'^  m_Name: (\w+)\s*$', path.read_text(encoding="utf-8-sig"), re.M)
    return [s for s in (*SLOTS, 'Muzzle') if s in names]


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('items', type=Path, help='Bundles/Items')
    parser.add_argument('export', type=Path, help='ExportedProject/Assets/coremasterbundle')
    args = parser.parse_args()
    print(json.dumps(audit(args.items, args.export), ensure_ascii=True, indent=2))
