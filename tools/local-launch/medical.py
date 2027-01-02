"""Pack linked legacy Use clips for a local kit. Read-only inputs, separate outputs."""
import argparse
import bisect
import hashlib
import json
import math
import re
import struct
from pathlib import Path

from publish_directory import publish_directory, write_complete


def load(path):
    return json.loads(path.read_bytes())


def encode(data):
    return json.dumps(data, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode()


def save(path, data):
    raw = encode(data)
    if path.name.startswith("anim_") and len(raw) > 68 * 1024:
        raise ValueError(f"Oversize clip {path.name} ({len(raw)})")
    path.parent.mkdir(parents=True, exist_ok=True)
    write_complete(path, raw)
    return hashlib.sha256(raw).hexdigest()


def skeleton(path):
    return parse_skeleton(path.read_bytes())


def parse_skeleton(data):
    if data[:8] != b"UPOSCHR1":
        raise ValueError("Unrecognized skeleton")
    offset = 148

    def unpack(fmt):
        nonlocal offset
        result = struct.unpack_from("<" + fmt, data, offset)
        offset += struct.calcsize("<" + fmt)
        return result

    def string():
        unpack(f"{unpack('I')[0]}s")

    for _ in range(unpack("I")[0]):
        string()
        unpack("40s")
    nodes = []
    for _ in range(unpack("I")[0]):
        for _ in range(2):
            string()
            unpack("qiQ32s")
        nodes.append(unpack("i10f")[1:])
    return nodes


def read_curves(path, action="Use", *, full_path=False):
    return parse_curves(path.read_text(encoding="utf-8"), path, action, full_path=full_path)


def parse_curves(text, path, action, *, full_path):
    if "m_Legacy: 1" not in text or re.search(r"weightedMode: [^0]", text):
        raise ValueError(f"Unsupported clip {path}")
    if not re.search(rf"^  m_Name: {re.escape(action)}$", text, re.M):
        raise ValueError(f"Expected {action} in {path}")
    curves = {}
    for kind in ("Rotation", "Position", "Scale"):
        section = text.split(f"  m_{kind}Curves:", 1)[1].split("\n  m_", 1)[0]
        for track in section.split("  - curve:")[1:]:
            joint = track.split("    path: ")[1].splitlines()[0]
            if not full_path:
                joint = joint.split("/")[-1]
            if (kind, joint) in curves:
                raise ValueError(f"Ambiguous curve {kind} {joint}")
            keys = {}
            for key in track.split("        time: ")[1:]:
                t = float(key.splitlines()[0])
                values = re.findall(r"^        (?:value|inSlope|outSlope): \{([^}]+)\}", key, re.M)
                if len(values) != 3:
                    raise ValueError("Expected value and two tangents")
                if not math.isfinite(t) or t < 0 or t in keys:
                    raise ValueError(f"Invalid key time on {joint}")
                axes = "xyzw" if kind == "Rotation" else "xyz"
                groups = [group.split(", ") for group in values]
                if any([v.split(": ")[0] for v in g] != list(axes) for g in groups):
                    raise ValueError(f"Unexpected axes on {joint}")
                keys[t] = [[float(v.split(": ")[1]) for v in g] for g in groups]
                if not all(math.isfinite(x) for v in keys[t] for x in v):
                    raise ValueError(f"Non-finite curve on {joint}")
            curves[kind, joint] = (sorted(keys), keys)
    return curves


def sample(curve, tick):
    times, keys = curve
    t = tick / 60
    i = bisect.bisect_right(times, t)
    if i == 0 or i == len(times):
        return keys[times[0 if i == 0 else -1]][0]
    a, b = times[i - 1:i + 1]
    u = (t - a) / (b - a)
    v = 1 - u
    return [v*v*((1+2*u)*x + (b-a)*u*p) + u*u*((1+2*v)*y - (b-a)*v*q)
            for x, p, y, q in zip(keys[a][0], keys[a][2], keys[b][0], keys[b][1])]


def norm(values):
    length = math.sqrt(sum(x*x for x in values))
    return [x/length for x in values]


def rotation_delta(bind, rotation):
    """Linear change of basis, also valid for quaternion component derivatives."""
    x, y, z, w = norm(bind)
    a, b, c, d = rotation
    return [-(w*a-x*d-y*c+z*b), -(w*b+x*c-y*d-z*a),
            w*c-x*b+y*a-z*d, w*d+x*a+y*b+z*c]


def relative(bind, rotation):
    return norm(rotation_delta(bind, rotation))


def compress(values):
    def clean(row):
        return [round(x, 7) if abs(x) > 0.0000005 else 0 for x in row]
    end = len(values)-1
    if all(max(v)-min(v) < 1e-6 for v in zip(*values)):
        zero = [0]*len(values[0])
        return [[k, clean(values[0]), zero, zero] for k in (0, end)]
    result = []
    for tick in range(0, end+1, 2):
        a, b = max(0, tick-1), min(end, tick+1)
        slope = clean([(y-x)/(b-a) for x, y in zip(values[a], values[b])])
        result.append([tick, clean(values[tick]), slope, slope])
    return result


def pack(nodes, generation, curves):
    joints = {"Left_Shoulder": 12, "Right_Shoulder": 13, "Left_Arm": 23, "Right_Arm": 24,
              "Left_Hand": 26, "Right_Hand": 27, "Left_Hook": 28, "Right_Hook": 29}
    ticks = round(60*max(times[-1] for times, _ in curves.values()))
    if ticks <= 0 or ticks % 2:
        raise ValueError("Expected a complete 30 Hz legacy action")
    rotations, vectors = [], []
    for joint, node in joints.items():
        bind = nodes[node]
        qs, ts = [], []
        for tick in range(ticks+1):
            q = relative(bind[3:7], sample(curves["Rotation", joint], tick))
            if sum(x*y for x, y in zip(q, qs[-1] if qs else [0, 0, 0, 1])) < 0:
                q = [-x for x in q]
            qs.append(q)
            t = sample(curves["Position", joint], tick)
            ts.append([(x-y)*s for x, y, s in zip(t, bind, [1, 1, -1])])
            if any(abs(x-1) > 1e-5 for x in sample(curves["Scale", joint], tick)):
                raise ValueError(f"Scale animation requires a separate channel on {joint}")
        rotations.append(dict(node=node, sign_mode="preserve", keys=compress(qs)))
        vectors.append(dict(node=node, kind="translation", keys=compress(ts)))
    return dict(schema=3, generation=generation, duration_ticks=ticks, playback="once",
                tracks=[], rotations=rotations, vectors=vectors)


def dat_fields(path):
    fields = {}
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        value = line.partition("//")[0].rstrip()
        if value and value[0].isalpha():
            key, *rest = value.split(maxsplit=1)
            fields[key] = rest[0] if rest else ""
    return fields


def describe(profiles, dat, fields):
    """Refresh visible values from the local definition, even for an unbound action."""
    kind = int(fields["ID"])
    if fields["Type"] not in ("Medical", "Food", "Water") or fields["Useable"] != "Consumeable":
        raise ValueError(f"Unknown consumption type for {kind}")
    if any(fields.get(k, "None") not in ("None", "Heal") for k in ("Bones_Modifier", "Bleeding_Modifier")):
        raise ValueError("Unsupported injury modifier")
    text = dat_fields(dat.parent / "English.dat")
    warning = None
    if int(fields.get("Food", 0)) + int(fields.get("Water", 0)) > 0:
        bundles = next(p for p in dat.parents if p.name.lower() == "bundles")
        labels = dat_fields(bundles.parent / "Localization/English/Player/PlayerDashboardInventory.dat")
        warning = labels["ItemDescription_ConsumeableMoldy"]
    for profile in profiles.values():
        entry = next(e for e in profile["catalog"] if e["definition"]["id"] == kind)
        if entry["name"] != text["Name"] or entry["definition"]["size"] != [int(fields["Size_X"]), int(fields["Size_Y"])]:
            raise ValueError(f"Catalog identity mismatch for {kind}")
        details = entry["details"]
        details["description"] = text["Description"]
        for key in ("Health", "Food", "Water"):
            details[key.lower()] = int(fields.get(key, 0))
        details["bleeding"] = fields.get("Bleeding_Modifier") == "Heal"
        details["bones"] = fields.get("Bones_Modifier") == "Heal"
        if warning:
            details["spoilage_warning"] = warning
    return kind


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--describe", type=Path, action="append", default=[], metavar="DAT")
    parser.add_argument("--bind", type=Path, nargs=3, action="append", required=True,
                        metavar=("DAT", "ANIMATIONS_PREFAB", "USE_CLIP"))
    args = parser.parse_args()
    if args.output.exists() or args.kit.resolve() in args.output.resolve().parents:
        parser.error("Choose a fresh output directory outside the kit")
    with publish_directory(args.output) as stage:
        messages = prepare(args, stage)
    for message in messages:
        print(*message)


def prepare(args, stage):
    messages = []
    nodes = skeleton(args.kit/"player/positions.bin")
    preview = load(args.kit/"player/preview.json")
    bank = load(args.kit/"player/animations.json")
    profiles = {p: load(args.kit/p/"inventory.json") for p in ("inventory", "normal")}
    actions = {a["sha256"]: a["id"] for a in bank["actions"]
               if a["id"].startswith("use_") and a["roots"] == [12, 13, 18]
               and a.get("first_person_base") == "idle" and "first_person" not in a}
    seen = set()
    for dat in args.describe:
        describe(profiles, dat, dat_fields(dat))
    for dat, prefab, clip in args.bind:
        fields = dat_fields(dat)
        guid = re.search(r"^guid: (\w+)$", Path(str(clip)+".meta").read_text(), re.M)[1]
        if (f"guid: {guid}," not in prefab.read_text() or dat.parent.name.lower() != prefab.parent.name.lower()
                or prefab.name.lower() != "animations.prefab"):
            raise ValueError("Invalid self-use binding")
        kind = describe(profiles, dat, fields)
        if kind in seen:
            raise ValueError("Repeated item")
        seen.add(kind)
        curves = read_curves(clip)
        if len(curves) != 51 or any(k in fields for k in (
                "Vision", "Warmth", "Experience", "Explosion", "Rewards", "Quest_Rewards",
                "EquipablePrefab", "Instantiated_Item_Name_Override", "EquipableModelParent", "LeftHook")):
            raise ValueError(f"Item {kind} needs additional behaviour or animated parts")
        anim = pack(nodes, preview["generation"], curves)
        digest = hashlib.sha256(encode(anim)).hexdigest()
        action = actions.get(digest)
        if action is None:
            action = f"use_{kind}"
            if any(a["id"] == action for a in bank["actions"]):
                raise ValueError("Duplicate use action")
            save(stage/f"player/anim_{action}.json", anim)
            bank["actions"].append(dict(id=action, sha256=digest, roots=[12, 13, 18], first_person_base="idle"))
            actions[digest] = action
        for profile in profiles.values():
            entry = next(e for e in profile["catalog"] if e["definition"]["id"] == kind)
            d = entry["details"]
            if not d["usable"] or d.get("treatment") is not None:
                raise ValueError(f"Unexpected binding on {kind}")
            t = dict(action=action, ticks=anim["duration_ticks"])
            for key in ("Virus", "Disinfectant", "Oxygen", "Energy"):
                if key in fields:
                    t[key.lower()] = int(fields[key])
            if fields.get("Randomize_Consume_Audio_Pitch", "true").lower() == "false":
                t["fixed_pitch"] = True
            d["treatment"] = t
        messages.append((kind, action, anim["duration_ticks"], digest))
    if len(bank["gestures"]) + sum(1 + ("first_person" in a) for a in bank["actions"]) > 32:
        raise ValueError("Too many overlay clips")
    preview["animation_set_sha256"] = save(stage/"player/animations.json", bank)
    messages.append(("preview", save(stage/"player/preview.json", preview)))
    for name, profile in profiles.items():
        messages.append((name, save(stage/name/"inventory.json", profile)))
    return messages


if __name__ == "__main__":
    main()
