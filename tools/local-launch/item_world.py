"""Prepare a local inventory and world overlay. Does not publish or install a launch kit."""
import argparse
import copy
import hashlib
import json
from pathlib import Path

INVENTORY_LIMIT = 96 * 1024


def checked(path, digest, limit):
    with path.open("rb") as f:
        blob = f.read(limit + 1)
    if len(blob) > limit or hashlib.sha256(blob).hexdigest() != digest:
        raise ValueError(f"{path.name}: size or SHA-256 mismatch")
    return blob


def indexed(rows, entry=False):
    found = {}
    for row in rows:
        kind = row["definition"]["id"] if entry else row["kind"]
        if type(kind) is not int or not 1 <= kind <= 65535 or kind in found:
            raise ValueError("invalid or duplicate item id")
        found[kind] = row
    if len(found) > 256:
        raise ValueError("too many item definitions")
    return found


def merge(profile, base, extra, models, sheet_digest, existing_only, new_world_quality=False):
    if base["schema"] != 1 or "page" in base or profile["schema"] != 2:
        raise ValueError("expected an inventory and a single-page ground profile")
    entries = indexed(profile["catalog"], True)
    old_shapes = indexed(base["shapes"])
    boxes = indexed(base["colliders"])
    incoming = indexed(extra["catalog"], True)
    shapes = indexed(models["shapes"])
    colliders = indexed(models["colliders"])
    if (entries.keys() != boxes.keys() or not old_shapes.keys() <= boxes.keys()
            or shapes.keys() != colliders.keys() or shapes.keys() != incoming.keys()):
        raise ValueError("missing or extra inventory models")
    newly_resolved = incoming.keys() - entries.keys()
    selected = []
    for kind, source in incoming.items():
        current = entries.get(kind)
        if not current and existing_only:
            continue
        row = copy.deepcopy(source)
        if current:
            prev, new = current["definition"], row["definition"]
            if {"slot": "none", **prev} != {"slot": "none", **new}:
                raise ValueError(f"{kind}: definition changed, recheck item placement")
            # A shape refresh must not silently disable the live Use binding.
            for field in ("treatment", "fill_label", "spoilage_warning"):
                if field in current["details"]:
                    row["details"][field] = current["details"][field]
        entries[kind] = row
        old_shapes.pop(kind, None)
        boxes[kind] = colliders[kind]
        selected.append(shapes[kind])
    if not selected or len(entries) > 256:
        raise ValueError("empty overlay or too many items")
    page = {"sha256": sheet_digest, "shapes": selected}
    scene = dict(base, shapes=list(old_shapes.values()), colliders=list(boxes.values()), page=page)
    if new_world_quality and not existing_only:
        # The local Normal fixture kept Tutorial's 100% placeholder on IDs
        # outside its initial catalogue. Never rewrite a saved instance here.
        scene["spawns"] = [
            dict(spawn, quality=None) if spawn["kind"] in newly_resolved else spawn
            for spawn in base["spawns"]
        ]
    return dict(profile, catalog=list(entries.values())), scene


def encode(data, limit):
    raw = json.dumps(data, ensure_ascii=False, allow_nan=False, sort_keys=True,
                     separators=(",", ":")).encode()
    if len(raw) > limit:
        raise ValueError(f"profile exceeds {limit} bytes")
    return raw


def build(base, inventory_sha256, source, files_sha256, font, font_sha256, target, existing_only,
          new_world_quality=False):
    manifest = json.loads(checked(source / "files.json", files_sha256, 256 * 1024))

    def asset(name, limit):
        data = checked(source / name, manifest[name]["sha256"], limit)
        if len(data) != manifest[name]["bytes"]:
            raise ValueError(f"{name}: wrong length")
        return data

    profile = json.loads(checked(base / "inventory.json", inventory_sha256, INVENTORY_LIMIT))
    ground = json.loads(checked(base / "ground.json", profile["ground_sha256"], 4 * 1024**2))
    tile = asset("ground.rgba", 512**2 * 4)
    if len(tile) != 512**2 * 4:
        raise ValueError("incomplete ground texture")
    metrics = checked(font / "glyphs.json", font_sha256, 32768)
    face = json.loads(metrics)
    atlas = checked(font / "glyphs.r8", face["sha256"], 512**2 * 2)
    extra = json.loads(asset("inventory.json", 64 * 1024))
    models = json.loads(asset("ground.json", 4 * 1024**2))
    info, scene = merge(profile, ground, extra, models, manifest["ground.rgba"]["sha256"],
                        existing_only, new_world_quality)
    letters = {g["code"] for g in face["glyphs"]}
    if any(ord(c) not in letters for item in info["catalog"] for c in item["name"]):
        raise ValueError("item name missing from dashboard font")
    raw = encode(scene, 4 * 1024**2)
    info.update(ground_sha256=hashlib.sha256(raw).hexdigest(), distance_font_sha256=font_sha256)
    inventory = encode(info, INVENTORY_LIMIT)
    target.mkdir(parents=True, exist_ok=False)
    for name, blob in (("ground.rgba", tile), ("ground.json", raw), ("glyphs.r8", atlas),
                       ("glyphs.json", metrics), ("inventory.json", inventory)):
        (target / name).write_bytes(blob)
    return hashlib.sha256(inventory).hexdigest()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("base", type=Path)
    cli.add_argument("--inventory-sha256", required=True)
    cli.add_argument("source", type=Path)
    cli.add_argument("--files-sha256", required=True)
    cli.add_argument("font", type=Path)
    cli.add_argument("--font-sha256", required=True)
    cli.add_argument("target", type=Path)
    cli.add_argument("--existing-only", action="store_true", help="restrict to previously loaded IDs")
    cli.add_argument("--new-world-quality", action="store_true",
                     help="Normal fixture only: roll quality for newly resolved map spawns")
    print(build(**vars(cli.parse_args())))
