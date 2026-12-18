"""Pack linked legacy Use clips for a local kit. Read-only inputs, separate outputs."""
import argparse
import bisect
import hashlib
import json
import math
import re
import struct
from pathlib import Path


def load(path):
    return json.loads(path.read_bytes())


def save(path, data):
    raw = json.dumps(data, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode()
    if path.name.startswith("anim_") and len(raw) > 65536:
        raise ValueError(f"Oversize clip {path.name} ({len(raw)})")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(raw)
    return hashlib.sha256(raw).hexdigest()


def skeleton(path):
    data = path.read_bytes()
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


def read_curves(path):
    text = path.read_text(encoding="utf-8")
    if "m_Legacy: 1" not in text or re.search(r"weightedMode: [^0]", text):
        raise ValueError(f"Unsupported clip {path}")
    if not re.search(r"^  m_Name: Use$", text, re.M):
        raise ValueError("Expected self-use")
    curves = {}
    for kind in ("Rotation", "Position", "Scale"):
        section = text.split(f"  m_{kind}Curves:", 1)[1].split("\n  m_", 1)[0]
        for track in section.split("  - curve:")[1:]:
            joint = track.split("    path: ")[1].splitlines()[0].split("/")[-1]
            keys = {}
            for key in track.split("        time: ")[1:]:
                t = float(key.splitlines()[0])
                values = re.findall(r"^        (?:value|inSlope|outSlope): \{([^}]+)\}", key, re.M)
                if len(values) != 3:
                    raise ValueError("Expected value and two tangents")
                keys[t] = [[float(v.split(": ")[1]) for v in group.split(", ")] for group in values]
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


def relative(bind, rotation):
    x, y, z, w = norm(bind)
    a, b, c, d = rotation
    return norm([-(w*a-x*d-y*c+z*b), -(w*b+x*c-y*d-z*a),
                 w*c-x*b+y*a-z*d, w*d+x*a+y*b+z*c])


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--bind", type=Path, nargs=3, action="append", required=True,
                        metavar=("DAT", "ANIMATIONS_PREFAB", "USE_CLIP"))
    args = parser.parse_args()
    if args.output.exists() or args.kit.resolve() in args.output.resolve().parents:
        parser.error("Choose a fresh output directory outside the kit")
    nodes = skeleton(args.kit/"player/positions.bin")
    preview = load(args.kit/"player/preview.json")
    bank = load(args.kit/"player/animations.json")
    profiles = {p: load(args.kit/p/"inventory.json") for p in ("inventory", "normal")}
    for dat, prefab, clip in args.bind:
        fields = dict(re.findall(r"^(\w+)\s+(\w+)$", dat.read_text(encoding="utf-8-sig"), re.M))
        guid = re.search(r"^guid: (\w+)$", Path(str(clip)+".meta").read_text(), re.M)[1]
        if f"guid: {guid}," not in prefab.read_text() or fields["Type"] != "Medical":
            raise ValueError("Invalid medical binding")
        kind = int(fields["ID"])
        action = f"use_{kind}"
        anim = pack(nodes, preview["generation"], read_curves(clip))
        digest = save(args.output/f"player/anim_{action}.json", anim)
        if any(a["id"] == action for a in bank["actions"]):
            raise ValueError("Duplicate use action")
        bank["actions"].append(dict(id=action, sha256=digest, roots=[12, 13, 18], first_person_base="idle"))
        for profile in profiles.values():
            entry = next(e for e in profile["catalog"] if e["definition"]["id"] == kind)
            d = entry["details"]
            if (d["health"], d["bleeding"], d["bones"]) != (
                    int(fields["Health"]), fields.get("Bleeding_Modifier") == "Heal",
                    fields.get("Bones_Modifier") == "Heal"):
                raise ValueError("Catalog disagrees with source")
            d["treatment"] = dict(action=action, ticks=anim["duration_ticks"])
        print(action, anim["duration_ticks"], digest)
    preview["animation_set_sha256"] = save(args.output/"player/animations.json", bank)
    print("preview", save(args.output/"player/preview.json", preview))
    for name, profile in profiles.items():
        print(name, save(args.output/name/"inventory.json", profile))


if __name__ == "__main__":
    main()
