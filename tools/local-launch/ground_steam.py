"""Join a pinned world page with its independently verified Item markers."""
import argparse
import hashlib
import json
from pathlib import Path

from item_world import checked, encode, indexed, INVENTORY_LIMIT


def markers(shapes, controls, recipes):
    page = indexed(shapes)
    if any(type(r["id"]) is not int for group in (controls, recipes) for r in group):
        raise ValueError("invalid marker ID")
    rows = {r["id"]: r for r in controls}
    if len(controls) != len(rows) or rows.keys() != page.keys():
        raise ValueError("the marker inventory must cover exactly one page")
    sources = {r["id"]: r for r in recipes}
    if (not 0 < len(sources) <= 64 or len(sources) != len(recipes)
            or sources.keys() != {k for k, r in rows.items() if "node" in r}):
        raise ValueError("missing or duplicate particle source")
    result = []
    for kind in sorted(sources):
        row = rows[kind]
        recipe = sources[kind]
        model = recipe["models"]["item"]
        if (any(type(row[k]) is not int for k in ("root", "node", "indices"))
                or row["asset_guid"] != recipe["guid"] or row["model_guid"] != model["guid"]
                or row["prefab"] != model["path"].lower() or row["root"] != int(model["root"])
                or row["node"] != int(model["node"]) or row["anchor"] != model["anchor"]
                or row["indices"] != len(page[kind]["shape"]["indices"])):
            raise ValueError(f"{kind}: ground marker mismatch")
        result.append(dict(kind=kind, **{key: row[key] for key in
                          ("asset_guid", "model_guid", "prefab", "root", "anchor", "node")}))
    return result


def build(base, inventory_sha256, controls, controls_sha256, target):
    inventory = json.loads(checked(base / "inventory.json", inventory_sha256, INVENTORY_LIMIT))
    ground = json.loads(checked(base / "ground.json", inventory["ground_sha256"], 4 << 20))
    page = ground["page"]
    if "particles" in page:
        raise ValueError("ground markers already present")
    checked(base / "ground.rgba", page["sha256"], 1 << 20)
    gear = json.loads(checked(base / "equipment.json", inventory["equipment_sha256"], 4 << 20))
    pins = gear["particles"]
    root = base / "held" / "particles"
    bank = json.loads(checked(root / "steam.json", pins["json_sha256"], 128 << 10))
    checked(root / "steam.rgba", pins["rgba_sha256"], 64 * 64 * 4)
    rows = json.loads(checked(controls, controls_sha256, 256 << 10))
    page["particles"] = markers(page["shapes"], rows, bank["models"])
    payload = encode(ground, 4 << 20)
    inventory["ground_sha256"] = hashlib.sha256(payload).hexdigest()
    header = encode(inventory, INVENTORY_LIMIT)
    # Write only the replacement manifests into a new local directory.
    target.mkdir(parents=True, exist_ok=False)
    (target / "ground.json").write_bytes(payload)
    (target / "inventory.json").write_bytes(header)
    return hashlib.sha256(header).hexdigest()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("base", type=Path)
    cli.add_argument("--inventory-sha256", required=True)
    cli.add_argument("controls", type=Path)
    cli.add_argument("--controls-sha256", required=True)
    cli.add_argument("target", type=Path)
    print(build(**vars(cli.parse_args())))
