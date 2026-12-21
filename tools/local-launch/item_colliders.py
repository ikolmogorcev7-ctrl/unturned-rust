"""Build or verify the colliders array for a local ground profile.

Use an installed Items directory and its matching Unity text export. Reads only.
The JSON output is local build input and a source receipt, never runtime code.
"""
import argparse
import hashlib
import json
import math
import re
import struct
from pathlib import Path, PurePosixPath


def require(ok, message):
    if not ok:
        raise ValueError(message)


def field(block, name):
    values = re.findall(r"^  " + re.escape(name) + r": (.+)$", block, re.M)
    require(len(values) == 1, f"missing or repeated {name}")
    return values[0].strip()


def reference(block, name):
    value = re.fullmatch(r"\{fileID: (-?\d+)\}", field(block, name))
    require(value, f"expected local {name}")
    return int(value[1])


def vector(block, name):
    v = re.fullmatch(r"\{x: ([^,]+), y: ([^,]+), z: ([^}]+)\}", field(block, name))
    require(v, f"invalid {name}")
    values = list(map(float, v.groups()))
    require(all(math.isfinite(x) for x in values), f"nonfinite {name}")
    return values


def extract(kind, text):
    # This importer accepts one root box. Reject other shapes rather than
    # silently substituting mesh bounds, icon measurements, or Equipable.
    blocks = {}
    for chunk in re.split(r"^--- ", text.replace("\r\n", "\n"), flags=re.M)[1:]:
        header = re.match(r"!u!(\d+) &(-?\d+)\n(\w+):\n", chunk)
        require(header, "unsupported prefab document")
        cls, key, name = int(header[1]), int(header[2]), header[3]
        require(key and key not in blocks, "invalid fileID")
        require(not name.endswith("Collider") or (cls, name) == (65, "BoxCollider"),
                f"unsupported {name}")
        require(name not in ("Rigidbody", "PrefabInstance"), f"unexpected {name}")
        blocks[key] = (name, chunk)

    boxes = [(key, data) for key, (name, data) in blocks.items() if name == "BoxCollider"]
    require(len(boxes) == 1, "expected exactly one BoxCollider")
    box_id, box = boxes[0]
    owner = reference(box, "m_GameObject")
    name, obj = blocks.get(owner, ("", ""))
    require(name == "GameObject" and field(obj, "m_Name") == "Item", "invalid box owner")
    require(field(obj, "m_Layer") == "13" and field(obj, "m_IsActive") == "1",
            "expected active item layer")
    ids = list(map(int, re.findall(r"^  - component: \{fileID: (-?\d+)\}$", obj, re.M)))
    require(ids.count(box_id) == 1, "detached box")
    transforms = [blocks[i][1] for i in ids if i in blocks and blocks[i][0] == "Transform"]
    require(len(transforms) == 1, "expected one transform")
    root = transforms[0]
    require(reference(root, "m_Father") == 0 and reference(root, "m_GameObject") == owner,
            "collider must belong to root")
    require(vector(root, "m_LocalScale") == [1, 1, 1], "unsupported root scale")
    require(field(box, "m_IsTrigger") == "0" and field(box, "m_Enabled") == "1",
            "expected enabled solid box")
    require(reference(box, "m_Material") == 0, "unsupported physics material")
    require(not re.search(r"^    m_Bits: (?!0$)", box, re.M), "unsupported layer override")
    size, center = vector(box, "m_Size"), vector(box, "m_Center")
    require(all(0 < x <= 8 for x in size) and all(abs(x) <= 4 for x in center),
            "collider exceeds ground profile limits")
    # spawnItem replaces the root position and orientation at runtime.
    # Convert Unity local coordinates only once. Lengths do not change sign.
    center[2] *= -1
    return {"kind": kind, "size": size, "center": center}


def sources(items, prefabs, kinds):
    result = {}
    for path in sorted(items.rglob("*.dat")):
        if path.stem.lower() not in ("asset", path.parent.name.lower()):
            continue
        original = path.read_bytes()
        data = original.removeprefix(b"\xef\xbb\xbf")
        if re.search(rb"^Pro\b", data, re.M | re.I):
            continue  # ItemManager rejects Pro drops
        ids = re.findall(rb"^ID[ \t]+(\d+)\b", data, re.M | re.I)
        if not any(int(i) in kinds for i in ids):
            continue
        require(len(ids) == 1, f"ambiguous ID in {path}")
        kind = int(ids[0])
        require(kind not in result, f"duplicate DAT for {kind}")
        bundle = re.findall(rb"^Master_Bundle_Override[ \t]+(\S+)", data, re.M | re.I)
        require(not bundle or bundle == [b"core.masterbundle"], f"unsupported bundle for {kind}")
        require(not re.search(rb"^(?:Exclude_From_Master_Bundle|Bundle_Path_Include_Filename)\b",
                              data, re.M | re.I), f"check bundle path for {kind}")
        override = re.findall(rb"^Bundle_Override_Path[ \t]+([^\r\n]+)", data, re.M | re.I)
        require(len(override) <= 1, f"duplicate bundle path for {kind}")
        folder = path.parent.relative_to(items).as_posix().lower()
        if override:
            raw_path = override[0].decode().strip().replace("\\", "/").lower()
            require(raw_path.startswith("/items/"), f"unexpected override for {kind}")
            folder = raw_path[len("/items/"):]
            require(re.fullmatch(r"[a-z0-9_ /-]+", folder) and not PurePosixPath(folder).is_absolute(),
                    f"invalid bundle path for {kind}")
        relative = folder + "/Item.prefab"
        raw = (prefabs / relative).read_bytes()
        try:
            collider = extract(kind, raw.decode("utf-8-sig"))
        except ValueError as exc:
            raise ValueError(f"{kind}, {relative}: {exc}") from exc
        result[kind] = (collider, {
            "kind": kind, "prefab": relative, "dat": path.relative_to(items).as_posix(),
            "prefab_sha256": hashlib.sha256(raw).hexdigest(),
            "dat_sha256": hashlib.sha256(original).hexdigest(),
        })
    require(result.keys() == kinds, f"missing source IDs {sorted(kinds - result.keys())}")
    return [result[i] for i in sorted(result)]


def verify(expected, rows):
    actual = {row["kind"]: row for row in rows}
    require(len(actual) == len(rows) == len(expected), "duplicate or missing ground colliders")
    def pack(v):
        return struct.pack("<3f", *(float(x) or 0. for x in v))

    for source in expected:
        kind = source["kind"]
        require(kind in actual, f"missing collider {kind}")
        for key in ("size", "center"):
            # Compare at native f32 precision, treating negative zero as zero.
            require(pack(source[key]) == pack(actual[kind][key]), f"{kind}: {key} mismatch")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("items", "prefabs", "inventory"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--check", action="store_true", help="verify the adjacent ground.json")
    args = parser.parse_args()
    inventory = json.loads(args.inventory.read_bytes())
    ids = [row["definition"]["id"] for row in inventory["catalog"]]
    require(ids and len(ids) == len(set(ids)), "empty or duplicate catalog")
    colliders, receipt = zip(*sources(args.items, args.prefabs, set(ids)))
    if args.check:
        ground = args.inventory.with_name("ground.json").read_bytes()
        require(hashlib.sha256(ground).hexdigest() == inventory["ground_sha256"], "ground hash")
        verify(colliders, json.loads(ground)["colliders"])
    print(json.dumps({"colliders": colliders, "sources": receipt}, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
