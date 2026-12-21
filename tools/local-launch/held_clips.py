"""Import verified local hand curves, with no packaging of game resources in Git."""
import argparse
import hashlib
import json
import re
import shutil
import struct
from pathlib import Path
from tempfile import TemporaryDirectory

import bounded_input
from gameplay_rules import (ANIMATIONS_LIMIT, CLIP_LIMIT, EQUIPMENT_LIMIT, INVENTORY_LIMIT,
                            PACKED_CLIP_LIMIT, PREVIEW_LIMIT)
from medical import encode, parse_curves, parse_skeleton, rotation_delta, save


# This profile is for the verified locally supplied right-handed rig only.
# Do not silently bind these numeric slots to another skeleton generation.
GENERATION = "504f4a6440778a21a961833e06b1c740b75125ff88d4b0c9d00e68c2dce94bc2"
RIG_SHA256 = "47cc9e9706b24d287c67e8200ead7772c19869022c486589b66fde3d632a68c2"
ROLES = ("Equip", "Use", "Aid", "Refill")
TRACKS = ("Rotation", "Position", "Scale")
RIG_LIMIT = 8 * 1024**2  # cache::character::MAX_FILE_BYTES
OVERLAY_LIMIT = 8 * 1024**2
# Offline text export budgets, separate from the packed runtime limits.
SOURCE_LIMIT = 8 * 1024**2
META_LIMIT = 1024**2
CATALOG_LIMIT = 16 * 1024**2


def joints():
    for side, slots in (("Left", (12, 23, 26, 28)), ("Right", (13, 24, 27, 29))):
        path = "Skeleton/Spine"
        for name, slot in zip(("Shoulder", "Arm", "Hand", "Hook"), slots, strict=True):
            path += f"/{side}_{name}"
            yield path, slot, name == "Hook"


def unity_text(data):
    # Match text-mode universal newlines without reopening the verified path.
    return data.decode("utf-8-sig").replace("\r\n", "\n").replace("\r", "\n")


def source(root, record):
    path = (root / record["path"]).resolve()
    meta_path = Path(str(path) + ".meta").resolve()
    if not path.is_relative_to(root) or not meta_path.is_relative_to(root):
        raise ValueError(f"Unverified source {path}")
    data = bounded_input.checked(path, record["sha256"], SOURCE_LIMIT)
    meta = unity_text(bounded_input.read_limited(meta_path, META_LIMIT, "source metadata"))
    if re.findall(r"^guid: ([a-f0-9]{32})$", meta, re.M) != [record["guid"]]:
        raise ValueError(f"GUID mismatch on {path}")
    return data


def single(x):
    return struct.unpack("<f", struct.pack("<f", x))[0]


def channel(curve, joint, kind, duration):
    """Align the sampled grid while preserving dt*slope on each side of each key."""
    def convert(values, derivative):
        if kind == "Rotation":
            return rotation_delta(joint[3:7], values)
        if kind == "Position":
            return [(v - (0 if derivative else rest))*sign
                    for v, rest, sign in zip(values, joint[:3], (1, 1, -1), strict=True)]
        return values

    times, data = curve
    grid = [single(t) for t in times]
    ticks = [round(t*60) for t in grid]
    if not times or ticks[0] < 0 or ticks[-1] > duration:
        raise ValueError("Missing or out-of-range key")
    if any(tick % 2 or abs(t*60 - tick) > 0.0002 for t, tick in zip(grid, ticks)):
        raise ValueError("Expected the original 30 Hz grid")
    if any(b <= a for a, b in zip(ticks, ticks[1:])):
        raise ValueError("Repeated key after rescaling")
    intervals = [(b-a)/(y-x) for a, b, x, y in zip(grid, grid[1:], ticks, ticks[1:])]
    result = []
    for i, t in enumerate(times):
        v, incoming, outgoing = (convert([single(x) for x in value], n > 0)
                                 for n, value in enumerate(data[t]))
        if kind == "Rotation" and abs(sum(x*x for x in v) - 1) > 1e-4:
            raise ValueError("Invalid quaternion")
        left = intervals[i-1] if i else 1/60
        right = intervals[i] if i < len(intervals) else 1/60
        result.append([ticks[i], v, [x*left for x in incoming], [x*right for x in outgoing]])
    # No extrapolation before the first or after the last authored key.
    zero = [0]*len(result[0][1])
    if ticks[0] > 0:
        result[0][2] = zero
        result.insert(0, [0, result[0][1], zero, zero])
    if ticks[-1] < duration:
        result[-1][3] = zero
        result.append([duration, result[-1][1], zero, zero])
    if not 2 <= len(result) <= 1024:
        raise ValueError("Track too large")
    return result


def pack(nodes, data, clip):
    path = clip["path"]
    duration = clip["ticks60"]
    if (clip["action"] not in ROLES or clip["fps"] != 30 or clip["events"]
            or not 1 <= duration <= 60000):
        raise ValueError(f"Unsupported clip {path}")
    curves = parse_curves(unity_text(data), path, clip["action"], full_path=True)
    if (set(curves) != {(k, p) for p in clip["paths"] for k in TRACKS}
            or round(max(times[-1] for times, _ in curves.values()) * 60) != duration):
        raise ValueError(f"Channel identity or duration mismatch on {path}")
    payload = bytearray()
    count = total = 0
    for name, node, hook in joints():
        if nodes[node][7:] != (1., 1., 1.):
            raise ValueError("Expected unit scale at rest")
        for code, kind in enumerate(TRACKS):
            tag = 3 if hook and code == 2 else code
            keys = channel(curves[kind, name], nodes[node], kind, duration)
            payload.extend(struct.pack("<BBH", node, tag, len(keys)))
            for t, v, left, right in keys:
                if tag == 2 and min(v) <= 0:
                    raise ValueError(f"Non-positive rig scale on {name}")
                payload.extend(struct.pack("<13f" if tag == 0 else "<10f", t, *v, *left, *right))
            count += 1
            total += len(keys)
    header = struct.pack("<8s32sIHHI", b"RIGACT01", bytes.fromhex(GENERATION),
                         duration, count, 0, total)
    if total > 8192 or len(header) + len(payload) > PACKED_CLIP_LIMIT:
        raise ValueError(f"Action budget exceeded on {path}")
    return header + payload


def index(catalog, assets, actions):
    bindings, seen, slots = {}, set(), set()
    for item in catalog["items"]:
        kind = item["id"]
        guid = item["guid"]
        if kind in bindings or guid in seen:
            raise ValueError("Duplicate item identity")
        seen.add(guid)
        prefab = unity_text(source(assets, item["animation_source"]))
        _, marker, table = prefab.partition("  m_Animations:\n")
        if not marker:
            raise ValueError(f"Missing animation table on {kind}")
        references = re.findall(r"^  - \{fileID: 7400000, guid: (\w+),", table, re.M)
        names = {}
        used = set()
        for role, binding in item["animations"].items():
            key = binding["path_id"]
            clip = catalog["clips"][key]
            slot = binding["slot"]
            if (clip["action"] != role or not 0 <= slot < len(references) or slot in used
                    or references[slot] != clip["guid"] or key != clip["path_id"]
                    or any(binding[k] != clip[k] for k in ("path", "ticks60", "seconds"))
                    or type(binding["enabled"]) is not bool):
                raise ValueError(f"Invalid source binding on {kind} {role}")
            used.add(slot)
            slots.add(key)
            if binding["enabled"]:
                names[role] = {"id": actions[key], "ticks": clip["ticks60"], "path_id": key}
        held = item["held"]
        if len(used) != len(references) or "Equip" not in names:
            raise ValueError(f"Incomplete action list for {kind}")
        model = item["world"] if held["source"] == "world" else held["source"]
        source(assets, model)
        bindings[kind] = dict(guid=guid, hook=held["hook"], instance=held["instance_name"],
                              model=model["guid"], actions=names)
    if slots != set(actions):
        raise ValueError("Unreferenced clips")
    return bindings


def rebind(kit, profile_name, bindings, target):
    folder = kit/profile_name
    profile = json.loads(bounded_input.read_limited(folder/"inventory.json", INVENTORY_LIMIT, "inventory"))
    gear = json.loads(bounded_input.checked(folder/"equipment.json", profile["equipment_sha256"],
                                            EQUIPMENT_LIMIT))
    replaced, retained = set(), set()
    for model in gear["models"]:
        kind = model["kind"]
        retained.update(model.get("sprint") or [])
        if kind in bindings:
            binding = bindings[kind]
            if model["hand"]["joint"] != {"LeftHook": 28, "RightHook": 29}[binding["hook"]]:
                raise ValueError(f"Unexpected attachment slot for {kind}")
            replaced.add(model["action"])
            model["action"] = binding["actions"]["Equip"]["id"]
        else:
            retained.add(model["action"])
    for item in profile["catalog"]:
        kind = item["definition"]["id"]
        treatment = item["details"].get("treatment")
        if not treatment:
            continue
        if kind not in bindings:
            retained.add(treatment["action"])
            continue
        # The hand layer alone never enables additional gameplay behaviours.
        action = bindings[kind]["actions"]["Use"]
        if action["ticks"] != treatment["ticks"]:
            raise ValueError(f"Mismatched use duration for {kind}")
        replaced.add(treatment["action"])
        treatment["action"] = action["id"]
    profile["equipment_sha256"] = save(target/profile_name/"equipment.json", gear)
    save(target/profile_name/"inventory.json", profile)
    return replaced - retained


def copy_others(folder, target, omit):
    # Replaced root files are written from verified buffers, never copied again.
    excluded = {folder/name for name in omit}
    shutil.copytree(folder, target, ignore=lambda src, names: [
        name for name in names if Path(src)/name in excluded
    ])


def build(kit, assets, catalog, target):
    player = kit/"player"
    preview = json.loads(bounded_input.read_limited(player/"preview.json", PREVIEW_LIMIT, "preview"))
    if preview["generation"] != GENERATION:
        raise ValueError("Wrong rig generation")
    positions = bounded_input.checked(player/"positions.bin", RIG_SHA256, RIG_LIMIT)
    nodes = parse_skeleton(positions)
    bank = json.loads(bounded_input.checked(player/"animations.json", preview["animation_set_sha256"],
                                            ANIMATIONS_LIMIT))
    actions, files, added, seen = {}, {}, [], set()
    packed_bytes = 0
    for key, clip in sorted(catalog["clips"].items()):
        payload = pack(nodes, source(assets, clip), clip)
        if clip["guid"] in seen:
            raise ValueError("Repeated clip GUID")
        seen.add(clip["guid"])
        # Equal hand tracks may belong to distinct models and action bindings.
        # Share only identical payloads. Keep each source path ID in the index.
        sha = hashlib.sha256(payload).hexdigest()
        name = "h_" + sha[:32]
        actions[key] = name
        if name in files:
            if files[name] != payload:
                raise ValueError("Colliding action IDs")
            continue
        packed_bytes += len(payload)
        if packed_bytes > OVERLAY_LIMIT:
            raise ValueError("Total overlay budget exceeded")
        files[name] = payload
        added.append(dict(id=name, sha256=sha,
                          roots=[12, 13, 18], first_person_base="idle", packed=True))
    bindings = index(catalog, assets, actions)
    # Copy only the input data folders. Never edit a launch kit in place.
    for folder in ("inventory", "normal", "ui", "player"):
        directory = kit/folder
        for path in (directory, *directory.rglob("*")):
            if path.is_symlink() or path.is_junction():
                raise ValueError(f"Linked input in kit {path}")
    for folder in ("inventory", "normal"):
        copy_others(kit/folder, target/folder, {"inventory.json", "equipment.json"})
    shutil.copytree(kit/"ui", target/"ui")
    retire = [rebind(kit, folder, bindings, target) for folder in ("inventory", "normal")]
    if retire[0] != retire[1] or not retire[0] <= {a["id"] for a in bank["actions"]}:
        raise ValueError("Inconsistent original actions across profiles")
    bank["actions"] = [a for a in bank["actions"] if a["id"] not in retire[0]] + added
    omit = {f"anim_{name}.json" for name in retire[0]}
    overlays = bank["gestures"] + bank["actions"]
    overlays += [a["first_person"] for a in bank["actions"] if "first_person" in a]
    ids = {a["id"] for a in overlays + bank["cycles"]}
    if (len(ids) != len(overlays) + len(bank["cycles"]) or len(overlays) > 112
            or any(not re.fullmatch("[a-z0-9_]{1,48}", name) for name in ids)
            or len(encode(bank)) > ANIMATIONS_LIMIT):
        raise ValueError("Invalid animation IDs, count or index size")
    # Do not let copytree read retained overlays before their individual limits.
    overlay_paths = {f"anim_{a['id']}.{'bin' if a.get('packed') else 'json'}": a
                     for a in overlays}
    omit.update({"positions.bin", "animations.json", "preview.json"})
    for name, action in overlay_paths.items():
        if action["id"] in files and (player/name).exists():
            raise FileExistsError(f"Generated overlay already exists in kit: {name}")
    omit.update(overlay_paths)
    output = target/"player"
    copy_others(player, output, omit)
    (output/"positions.bin").write_bytes(positions)
    total = 0
    for name, action in overlay_paths.items():
        limit = min(PACKED_CLIP_LIMIT if action.get("packed") else CLIP_LIMIT,
                    OVERLAY_LIMIT - total)
        payload = files.get(action["id"])
        if payload is None:
            payload = bounded_input.checked(player/name, action["sha256"], limit)
        if len(payload) > limit:
            raise ValueError("Total overlay budget exceeded")
        with (output/name).open("xb") as stream:
            stream.write(payload)
        total += len(bounded_input.checked(output/name, action["sha256"], limit))
    preview["animation_set_sha256"] = save(target/"player/animations.json", bank)
    save(target/"player/preview.json", preview)
    save(target/"bindings.json", dict(schema=1, generation=GENERATION, items=bindings))
    print("Items", len(bindings), "bound actions", sum(len(b["actions"]) for b in bindings.values()))
    print("Sources", len(actions), "packed", len(files), "bytes", packed_bytes,
          "largest", max(map(len, files.values())))
    print("Overlays", len(overlays), "bytes", total, "manifest", preview["animation_set_sha256"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("kit", "assets", "catalog", "output"):
        parser.add_argument("--" + key, required=True, type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    for p in (args.kit, args.assets, args.catalog.parent):
        if output.exists() or output.is_relative_to(p.resolve()):
            parser.error("Choose a fresh output directory outside the inputs")
    with TemporaryDirectory(dir=output.parent) as tmp:
        target = Path(tmp)/"candidate"
        catalog = json.loads(bounded_input.read_limited(args.catalog, CATALOG_LIMIT, "catalog"))
        build(args.kit, args.assets.resolve(), catalog, target)
        target.rename(output)


if __name__ == "__main__":
    main()
