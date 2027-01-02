"""Bind local Inspect boxes to an existing compact gear generation, off the frame path."""
import argparse
from collections import Counter
import hashlib
import json
import math
import re
from pathlib import Path

from item_world import INVENTORY_LIMIT, checked, indexed
from publish_directory import publish_files


def box(row, layer, tag):
    if (row["layer"] != layer or row["tag"] != tag or row["trigger"] is not (layer == 9)
            or row["scale"] != [1, 1, 1] or len(row["center"]) != 3 or len(row["size"]) != 3
            or not all(math.isfinite(x) and abs(x) <= 4 for x in row["center"])
            or not all(0 < x <= 8 for x in row["size"])):
        raise ValueError(f"{row['name']}: unexpected Inspect collider")
    return {"size": row["size"], "center": row["center"]}


def socket(row, binding):
    if any(row[k] != binding[k] for k in ("joint", "offset", "rotation")):
        raise ValueError(f"{row['name']}: socket mismatch")


def moving_root(folder, bank, item, model, row):
    guid = item["model"]
    meta = bank["models"][guid]
    if (not re.fullmatch("[0-9a-f]{32}", guid) or meta["file"] != f"models/{guid}.json"
            or guid != row["prefab_guid"] or item["instance_name"] != row["name"]
            or item["guid"] != row["guid"] or item["guid"] != model["parts"]["guid"]
            or model["hand"]["joint"] != row["joint"] or model["hand"]["offset"] != [0]*3
            or model["hand"]["rotation"] != [0, 0, 0, 1]):
        raise ValueError(f"{row['kind']}: active prefab or hook mismatch")
    root = json.loads(checked(folder / meta["file"], meta["sha256"], 1024**2))["nodes"][0]
    tracks = sorted(a["name"] for a in item["actions"] if 0 in a["bindings"])
    if ([root["t"], root["r"], root["s"]] != [row["offset"], row["rotation"], row["scale"]]
            or tracks != sorted(row["root_tracks"])):
        raise ValueError(f"{row['kind']}: animated root mismatch")


def bind(folder, profile, gear, source):
    if (source["schema"] != 1 or source["units"] != "native_m_full_size"
            or source["quaternion"] != "xyzw" or source["distance"] != 8
            or source["mask"] != 0x2600 or source["triggers"] is not True
            or gear["schema"] != 4 or "inspect" in gear):
        raise ValueError("unexpected Inspect source or equipment")
    catalog = indexed(profile["catalog"], True)
    models, active = indexed(gear["models"]), indexed(source["active"])
    wear = indexed(source["wear"])
    bank = json.loads(checked(folder / "held.json", gear["held_sha256"], 1024**2))
    moving = {i["id"]: i for i in bank["items"]}
    if (len(moving) != len(bank["items"]) or set(moving) != {k for k, m in models.items() if m.get("parts")}
            or models.keys() != active.keys() or not (models.keys() | wear.keys()) <= catalog.keys()):
        raise ValueError("incomplete Inspect coverage")
    anchors = []
    for row in source["body"] + source["wear"]:
        if row["offset"] != [0, 0, 0] or row["rotation"] != [0, 0, 0, 1]:
            raise ValueError("unexpected body or clothing socket")
        if "kind" in row:
            target = {"Worn": row["kind"]}
            shape = box(row, 10, "Enemy")
        else:
            if row["action"] not in (None, "Shirt", "Pants"):
                raise ValueError("unsupported body action")
            target = row["action"] or "Block"
            shape = box(row, 9, "Player")
        anchors.append({"joint": row["joint"], "target": target, "shape": shape})
    if (Counter(b["action"] for b in source["body"]) != {None: 1, "Shirt": 3, "Pants": 2}
            or len({b["joint"] for b in source["body"]}) != 6):
        raise ValueError("incomplete body")
    gear["inspect"] = anchors
    stowed = {(m["kind"], i): s for m in models.values() for i, s in enumerate(m["stow"]) if s}
    for kind, row in active.items():
        model = models[kind]
        if "inspect" in model or row["use_parts_root"] is not (kind in moving):
            raise ValueError("inconsistent active binding")
        if kind in moving:
            moving_root(folder, bank, moving[kind], model, row)
        else:
            socket(row, model["hand"])
        model["inspect"] = {"hand": box(row, 13, "Item")}
    for row in source["stow"]:
        key = (row["kind"], row["page"])
        if key not in stowed:
            raise ValueError("unexpected holster")
        socket(row, stowed.pop(key))
        forms = models[key[0]]["inspect"]
        shape = box(row, 13, "Item")
        if forms.setdefault("stowed", shape) != shape:
            raise ValueError("conflicting holster shapes")
    if stowed:
        raise ValueError("missing holster")


def encode(obj):
    return (json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":"),
                       allow_nan=False) + "\n").encode()


def prepare(folder, source, digest):
    data = json.loads(checked(source, digest, 256 * 1024))
    with (folder / "inventory.json").open("rb") as f:
        raw = f.read(INVENTORY_LIMIT + 1)
    if len(raw) > INVENTORY_LIMIT:
        raise ValueError("oversized profile")
    profile = json.loads(raw)
    gear = json.loads(checked(folder / "equipment.json", profile["equipment_sha256"], 1024**2))
    bind(folder / "held", profile, gear, data)
    equipment = encode(gear)
    profile["equipment_sha256"] = hashlib.sha256(equipment).hexdigest()
    inventory = encode(profile)
    if len(inventory) > INVENTORY_LIMIT or len(equipment) > 1024**2:
        raise ValueError("Inspect profile exceeds budget")
    return {"equipment.json": equipment, "inventory.json": inventory}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("source", type=Path)
    parser.add_argument("sha256")
    parser.add_argument("overlay", type=Path)
    args = parser.parse_args()
    outputs = prepare(args.folder, args.source, args.sha256)
    publish_files(args.overlay, outputs, parents=False)
    for name, blob in outputs.items():
        print(name, len(blob), hashlib.sha256(blob).hexdigest())
