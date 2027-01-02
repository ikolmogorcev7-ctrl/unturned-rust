"""Compile an inventory into numeric simulation data. Never copy meshes into rules."""
import argparse
import hashlib
import json
import re
import struct
from pathlib import Path

from bounded_input import checked, read_limited
from publish_directory import publish_file

# Match the dashboard, character preview, animation set and scene readers.
INVENTORY_LIMIT = 16 * 1024**2
PREVIEW_LIMIT = 4096
ANIMATIONS_LIMIT = 32 * 1024
EQUIPMENT_LIMIT = 1024**2
GROUND_LIMIT = 4 * 1024**2
CLIP_LIMIT = 68 * 1024
PACKED_CLIP_LIMIT = 384 * 1024
SCENE_LIMIT = 128 * 1024**2


def encoded(obj):
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, allow_nan=False,
                      separators=(",", ":")).encode("utf-8")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def verified(path, pin, limit=GROUND_LIMIT):
    return checked(path, pin, limit)


def duration(player, clips, name):
    if not re.fullmatch(r"[a-zA-Z0-9_]{1,100}", name):
        raise ValueError("Invalid action identifier")
    clip = clips[name]
    packed = clip.get("packed", False)
    path = player / ("anim_" + name + (".bin" if packed else ".json"))
    data = verified(path, clip["sha256"], PACKED_CLIP_LIMIT if packed else CLIP_LIMIT)
    if packed:
        if len(data) < 44 or data[:8] != b"RIGACT01":
            raise ValueError("Invalid clip header")
        return struct.unpack_from("<I", data, 40)[0]
    return json.loads(data)["duration_ticks"]


def ground(shape, collider):
    # Same +90 X basis as renderer/ground.rs. Only referenced vertices count.
    vertices = shape["vertices"]
    points = [(x, -z, y) for x, y, z in
              (vertices[i] for i in shape["indices"] if type(i) is int and 0 <= i < len(vertices))]
    if not points or len(points) != len(shape["indices"]):
        raise ValueError("Invalid physical bounds")
    low = list(map(min, zip(*points)))
    high = list(map(max, zip(*points)))
    root = [-(low[0] + high[0])/2, -low[1], -(low[2] + high[2])/2]
    x, y, z = collider.get("model_offset", [0, 0, 0])
    pivot = [root[0]-x, root[1]+z, root[2]-y]
    x, y, z = collider["center"]
    return dict(pivot=pivot, height=(high[1] - low[1])/2,
                center=[pivot[0]+x, pivot[1]-z, pivot[2]+y],
                half=[v/2 for v in collider["size"]])


def action(details):
    if "treatment" in details and "refill" in details:
        raise ValueError("Ambiguous item action")
    if "treatment" in details:
        t = details["treatment"]
        effect = {k: details.get(k, 0) for k in ("food", "water", "health")}
        for key in ("virus", "disinfectant", "energy", "vision", "warmth", "oxygen"):
            effect[key] = t.get(key, 0)
        if details.get("bleeding"):
            effect["bleeding"] = False
        if details.get("bones"):
            effect["broken"] = False
        return dict(consume=dict(ticks=t["ticks"], reward=t.get("reward"), effect=effect))
    if "refill" in details:
        refill = details["refill"]
        return dict(flask=dict(drink=refill["drink"]["ticks"], transfer=refill["refill"]["ticks"]))
    return None


def keyed(rows, key):
    result = {row[key]: row for row in rows}
    if len(result) != len(rows):
        raise ValueError(f"Duplicate {key}")
    return result


def build(profile, player, map_path=None):
    folder = profile.parent
    inv = json.loads(read_limited(profile, INVENTORY_LIMIT, "inventory"))
    preview = json.loads(read_limited(player / "preview.json", PREVIEW_LIMIT, "preview"))
    bank = json.loads(verified(player / "animations.json", preview["animation_set_sha256"],
                               ANIMATIONS_LIMIT))
    clips = keyed(bank["actions"], "id")
    gestures = []
    for row in bank.get("gestures", []):
        hold = row.get("hold")
        if hold is not None:
            hold = {k: hold[k] for k in ("stance", "level_view") if k in hold}
        gestures.append(dict(id=row["id"], hold=hold))
    equipment = json.loads(verified(folder / "equipment.json", inv["equipment_sha256"],
                                    EQUIPMENT_LIMIT))
    models = keyed(equipment["models"], "kind")
    scene = json.loads(verified(folder / "ground.json", inv["ground_sha256"], GROUND_LIMIT))
    physics = keyed(scene["colliders"], "kind")
    override = keyed(scene["shapes"] + (scene.get("page") or {}).get("shapes", []), "kind")
    definitions = {}
    for entry in inv["catalog"]:
        definition = entry["definition"]
        k = definition["id"]
        details = entry.get("details", {})
        usable = details.get("usable", False)
        if k in definitions or usable != (k in models):
            raise ValueError(f"Ambiguous item {k}")
        mesh = override[k] if k in override else models[k]
        ticks = duration(player, clips, models[k]["action"]) if usable else None
        definitions[k] = dict(definition=definition, usable=usable, equip_ticks=ticks,
                              action=action(details), ground=ground(mesh["shape"], physics[k]))
    if (set(physics) != set(definitions) or not models.keys() <= definitions.keys()
            or not override.keys() <= definitions.keys()):
        raise ValueError("Physical coverage mismatch")
    items = keyed(inv["items"], "id")
    for item, condition in keyed(inv.get("condition", []), "item").items():
        items[item]["quality"] = condition["percent"]
    rules = dict(schema=1, hands=inv["hands"], nearby=inv["nearby"],
                        catalog=list(definitions.values()), items=list(items.values()),
                        **({"gestures": gestures} if gestures else {}),
                        shortcuts=inv.get("shortcuts", [None]*8))
    if map_path is not None:
        # Keep the presentation-free export identical to the stress fixture.
        import sys
        sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "qa"))
        try:
            from inventory_variants import bind_geometry, bind_map
        finally:
            sys.path.pop(0)
        bind_geometry(rules, scene, read_limited(map_path, SCENE_LIMIT, "scene"))
        bind_map(rules, scene, inv)
    return encoded(rules)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", type=Path)
    parser.add_argument("player", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--scene", type=Path, help="Include the matching numeric physics map")
    args = parser.parse_args()
    payload = build(args.profile, args.player, args.scene)
    publish_file(args.output, payload)
    print("rules_sha256", digest(payload))
